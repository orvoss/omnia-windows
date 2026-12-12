//! The pure parts of the website sign-ins (port of omnia-android's `OmniaLoginCookies` and the cookie half of
//! `OmniaGoogleSignIn`): where a `cookies` login step's values are looked for in the sign-in window, how they're
//! picked, and the scripts that window runs in the page. The window itself (`app/src/login_web.rs`) feeds these what
//! it saw.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::bridge_login::{CookieField, CookieSource, InitialCookie};

/// The URL to ask the cookie store for a source's cookies: its `cookie_domain` (without a leading dot), else the
/// step's URL.
pub fn cookie_url(source: &CookieSource, step_url: &str) -> String {
    domain_url(source.cookie_domain.as_deref()).unwrap_or_else(|| step_url.to_owned())
}

/// The URL an initial cookie is set on: its domain, else the step's URL.
pub fn initial_cookie_url(cookie: &InitialCookie, step_url: &str) -> String {
    domain_url(cookie.domain.as_deref()).unwrap_or_else(|| step_url.to_owned())
}

fn domain_url(domain: Option<&str>) -> Option<String> {
    domain.map(|d| d.trim_start_matches('.')).filter(|d| !d.is_empty()).map(|d| format!("https://{d}"))
}

/// Whether `value` fits `pattern` (a bridge's regex, unanchored like Go's); a pattern Rust can't read is taken as
/// fitting.
pub fn matches(pattern: Option<&str>, value: &str) -> bool {
    match pattern {
        None | Some("") => true,
        Some(pattern) => regex::Regex::new(pattern).map(|re| re.is_match(value)).unwrap_or(true),
    }
}

/// A request header the page sent: its URL, the header's name and value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenHeader {
    pub url: String,
    pub name: String,
    pub value: String,
}

/// The value of the source's header (any case) in `header` if its URL matches the source's `request_url_regex`.
pub fn header_value<'a>(source: &CookieSource, header: &'a SeenHeader) -> Option<&'a str> {
    if let Some(re) = &source.request_url_regex
        && !regex::Regex::new(re).map(|re| re.is_match(&header.url)).unwrap_or(false)
    {
        return None;
    }
    (header.name.eq_ignore_ascii_case(&source.name) && !header.value.is_empty()).then_some(header.value.as_str())
}

/// What was seen in the sign-in window. `cookies`: the cookie store's cookies for a URL. `local_storage`: the local
/// storage items found. `headers`: per field id, the request header value seen. `extracted`: per field id, what
/// `extract_js` gave (wins over the rest).
pub struct Seen<'a> {
    pub cookies: &'a dyn Fn(&str) -> HashMap<String, String>,
    pub local_storage: &'a HashMap<String, String>,
    pub headers: &'a HashMap<String, String>,
    pub extracted: &'a HashMap<String, String>,
}

/// The value found for each field (only those with a value fitting their pattern).
pub fn collect(fields: &[CookieField], step_url: &str, seen: &Seen<'_>) -> HashMap<String, String> {
    let mut cookie_cache: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut values = HashMap::new();
    for field in fields {
        let fits = |v: &String| !v.is_empty() && matches(field.pattern.as_deref(), v);
        let mut value = seen.extracted.get(&field.id).filter(|v| fits(v)).cloned();
        if value.is_none() {
            for source in &field.sources {
                let found = match source.kind.as_str() {
                    "cookie" => {
                        let url = cookie_url(source, step_url);
                        cookie_cache.entry(url.clone()).or_insert_with(|| (seen.cookies)(&url)).get(&source.name).cloned()
                    }
                    "local_storage" => seen.local_storage.get(&source.name).cloned(),
                    "request_header" => seen.headers.get(&field.id).cloned(),
                    _ => None,
                };
                if let Some(found) = found.filter(|v| fits(v)) {
                    value = Some(found);
                    break;
                }
            }
        }
        if let Some(value) = value {
            values.insert(field.id.clone(), value);
        }
    }
    values
}

/// The ids of required fields with no value in `values`.
pub fn missing(fields: &[CookieField], values: &HashMap<String, String>) -> Vec<String> {
    fields
        .iter()
        .filter(|f| f.required && values.get(&f.id).is_none_or(|v| v.is_empty()))
        .map(|f| f.id.clone())
        .collect()
}

/// The local storage names the fields need looked at.
pub fn local_storage_names(fields: &[CookieField]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for source in fields.iter().flat_map(|f| &f.sources) {
        if source.kind == "local_storage" && !names.contains(&source.name) {
            names.push(source.name.clone());
        }
    }
    names
}

/// The request header names the fields need looked at, lowercase.
pub fn header_names(fields: &[CookieField]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for source in fields.iter().flat_map(|f| &f.sources) {
        let name = source.name.to_ascii_lowercase();
        if source.kind == "request_header" && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Per field id, the last value of its request header sources among `headers` (oldest first) that fits its pattern.
pub fn header_values(fields: &[CookieField], headers: &[SeenHeader]) -> HashMap<String, String> {
    let mut values = HashMap::new();
    for header in headers {
        for field in fields {
            for source in field.sources.iter().filter(|s| s.kind == "request_header") {
                if let Some(value) = header_value(source, header).filter(|v| matches(field.pattern.as_deref(), v)) {
                    values.insert(field.id.clone(), value.to_owned());
                }
            }
        }
    }
    values
}

/// The string values of a JSON object (nulls and nested values left out; numbers and booleans as text).
pub fn string_values(object: &Map<String, Value>) -> HashMap<String, String> {
    object
        .iter()
        .filter_map(|(key, value)| {
            let text = match value {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => return None,
            };
            Some((key.clone(), text))
        })
        .collect()
}

/// A JavaScript string literal of `text`.
fn js_string(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

/// Runs in every page of the sign-in window before the page's own scripts: notes the values of the request headers
/// named `header_names` (lowercase) that the page's `fetch` and `XMLHttpRequest` calls set, for [`page_script`] to
/// read. (A desktop webview has no hook for every request like Android's `shouldInterceptRequest`; the headers the
/// bridges want are the ones the sites' own scripts add.)
pub fn init_script(header_names: &[String]) -> String {
    let names = Value::from(header_names.to_vec()).to_string();
    format!(
        r#"(function(){{
var names={names};if(!names.length||window.__omniaHeaders)return;window.__omniaHeaders=[];
function note(url,name,value){{try{{if(names.indexOf(String(name).toLowerCase())<0||!value)return;var l=window.__omniaHeaders;l.push([String(url),String(name),String(value)]);if(l.length>50)l.shift()}}catch(e){{}}}}
function abs(u){{try{{return new URL(u,location.href).href}}catch(e){{return String(u)}}}}
var open=XMLHttpRequest.prototype.open,set=XMLHttpRequest.prototype.setRequestHeader;
XMLHttpRequest.prototype.open=function(m,u){{this.__omniaUrl=abs(u);return open.apply(this,arguments)}};
XMLHttpRequest.prototype.setRequestHeader=function(n,v){{note(this.__omniaUrl||"",n,v);return set.apply(this,arguments)}};
var f=window.fetch;if(f)window.fetch=function(input,init){{try{{var url=abs(typeof input==="string"||input instanceof URL?input:input.url);
var h=new Headers((init&&init.headers)||(input instanceof Request?input.headers:undefined));h.forEach(function(v,n){{note(url,n,v)}})}}catch(e){{}}return f.apply(this,arguments)}};
}})();"#
    )
}

/// Polled in the sign-in window: gives, as a JSON string, the page's URL, the local storage items `storage_names`,
/// the headers [`init_script`] noted and what `extract_js` resolved to (started once per page while `extract_js` is
/// given; its result is kept on the page until it navigates).
pub fn page_script(storage_names: &[String], extract_js: Option<&str>) -> String {
    let names = Value::from(storage_names.to_vec()).to_string();
    let extract = match extract_js {
        Some(js) => format!(
            "if(!window.__omniaExtracting){{window.__omniaExtracting=true;try{{Promise.resolve(eval({})).then(function(r){{window.__omniaExtracted=JSON.stringify(r)}}).catch(function(e){{}})}}catch(e){{}}}}",
            js_string(js)
        ),
        None => String::new(),
    };
    format!(
        r#"(function(){{{extract}var s={{}};{names}.forEach(function(n){{try{{var v=window.localStorage.getItem(n);if(v!==null)s[n]=v}}catch(e){{}}}});
var x=null;try{{x=window.__omniaExtracted?JSON.parse(window.__omniaExtracted):null}}catch(e){{}}
var h=window.__omniaHeaders||[];window.__omniaHeaders&&(window.__omniaHeaders=[]);
return JSON.stringify({{url:location.href,storage:s,headers:h,extracted:x}})}})()"#
    )
}

/// What [`page_script`] gave.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PageSeen {
    pub url: String,
    pub local_storage: HashMap<String, String>,
    pub headers: Vec<SeenHeader>,
    pub extracted: HashMap<String, String>,
}

/// Reads [`page_script`]'s result as the webview hands it back: the JSON of the script's value, a string holding
/// JSON (some engines give the string itself).
pub fn parse_page(result: &str) -> PageSeen {
    let mut value: Value = serde_json::from_str(result).unwrap_or(Value::Null);
    if let Value::String(inner) = &value {
        value = serde_json::from_str(inner).unwrap_or(Value::Null);
    }
    let Value::Object(object) = value else { return PageSeen::default() };
    let map = |key: &str| object.get(key).and_then(Value::as_object).map(string_values).unwrap_or_default();
    let headers = object
        .get("headers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|h| {
            let h = h.as_array()?;
            Some(SeenHeader {
                url: h.first()?.as_str()?.to_owned(),
                name: h.get(1)?.as_str()?.to_owned(),
                value: h.get(2)?.as_str()?.to_owned(),
            })
        })
        .collect();
    PageSeen {
        url: object.get("url").and_then(Value::as_str).unwrap_or_default().to_owned(),
        local_storage: map("storage"),
        headers,
        extracted: map("extracted"),
    }
}

/// Discord's login page and its API, whose requests carry the account's token.
pub const DISCORD_LOGIN_URL: &str = "https://discord.com/login";
const DISCORD_API_URL: &str = "https://discord.com/api/";

/// The Discord account token among `headers`: the `Authorization` of a request to Discord's API. A user token is the
/// bare string; bots' and OAuth ones have a scheme before it.
pub fn discord_token(headers: &[SeenHeader]) -> Option<String> {
    headers
        .iter()
        .find(|h| {
            h.url.starts_with(DISCORD_API_URL)
                && h.name.eq_ignore_ascii_case("authorization")
                && !h.value.trim().is_empty()
                && !h.value.contains(' ')
        })
        .map(|h| h.value.clone())
}

/// Google Messages' Google sign-in: the account chooser, which goes on to Messages for web once signed in.
pub const GOOGLE_MESSAGES_SIGN_IN_URL: &str =
    "https://accounts.google.com/AccountChooser?continue=https://messages.google.com/web/config";
pub const GOOGLE_MESSAGES_URL: &str = "https://messages.google.com/";

/// The cookies the bridge reads (its `cookieFields`); OSID is set on messages.google.com, the rest on .google.com.
const GOOGLE_MESSAGES_REQUIRED_COOKIES: [&str; 6] = ["SID", "HSID", "OSID", "SSID", "APISID", "SAPISID"];
const GOOGLE_MESSAGES_OPTIONAL_COOKIES: [&str; 1] = ["__Secure-1PSIDTS"];

/// The bridge's cookies from the cookies sent to messages.google.com, or `None` while any it needs is missing.
pub fn google_messages_cookies(cookies: &HashMap<String, String>) -> Option<Map<String, Value>> {
    if GOOGLE_MESSAGES_REQUIRED_COOKIES.iter().any(|name| cookies.get(*name).is_none_or(|v| v.is_empty())) {
        return None;
    }
    Some(
        GOOGLE_MESSAGES_REQUIRED_COOKIES
            .iter()
            .chain(&GOOGLE_MESSAGES_OPTIONAL_COOKIES)
            .filter_map(|name| cookies.get(*name).map(|v| (name.to_string(), Value::String(v.clone()))))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP_URL: &str = "https://www.example.com/login";

    fn source(kind: &str, name: &str, regex: Option<&str>, domain: Option<&str>) -> CookieSource {
        CookieSource {
            kind: kind.into(),
            name: name.into(),
            request_url_regex: regex.map(Into::into),
            cookie_domain: domain.map(Into::into),
        }
    }

    fn cookie(name: &str, domain: Option<&str>) -> CookieSource {
        source("cookie", name, None, domain)
    }

    fn field(id: &str, required: bool, pattern: Option<&str>, sources: Vec<CookieSource>) -> CookieField {
        CookieField { id: id.into(), required, pattern: pattern.map(Into::into), sources }
    }

    fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn header(url: &str, name: &str, value: &str) -> SeenHeader {
        SeenHeader { url: url.into(), name: name.into(), value: value.into() }
    }

    #[test]
    fn cookies_are_read_from_their_domain() {
        let fields = vec![
            field("sid", true, None, vec![cookie("SID", Some(".google.com"))]),
            field("local", true, None, vec![cookie("L", None)]),
        ];
        let asked = std::cell::RefCell::new(Vec::new());
        let cookies = |url: &str| {
            asked.borrow_mut().push(url.to_owned());
            if url == "https://google.com" { map(&[("SID", "abc"), ("X", "1")]) } else { map(&[("L", "lll")]) }
        };
        let empty = HashMap::new();
        let seen = Seen { cookies: &cookies, local_storage: &empty, headers: &empty, extracted: &empty };
        assert_eq!(collect(&fields, STEP_URL, &seen), map(&[("sid", "abc"), ("local", "lll")]));
        assert_eq!(*asked.borrow(), vec!["https://google.com".to_owned(), STEP_URL.to_owned()]);
    }

    #[test]
    fn a_value_that_doesnt_fit_the_pattern_or_is_empty_doesnt_count() {
        let fields =
            vec![field("a", true, Some("^AQ"), vec![cookie("a", None)]), field("b", false, None, vec![cookie("b", None)])];
        let cookies = |_: &str| map(&[("a", "zzz"), ("b", "")]);
        let empty = HashMap::new();
        let seen = Seen { cookies: &cookies, local_storage: &empty, headers: &empty, extracted: &empty };
        let values = collect(&fields, STEP_URL, &seen);
        assert!(values.is_empty());
        assert_eq!(missing(&fields, &values), vec!["a"]);
    }

    #[test]
    fn the_first_source_with_a_value_wins_and_extracted_values_beat_them() {
        let fields = vec![
            field("token", true, None, vec![source("local_storage", "tok", None, None), cookie("tok", None)]),
            field("csrf", true, None, vec![source("request_header", "X-Csrf", Some("api"), None)]),
            field("js", true, None, vec![cookie("js", None)]),
            field("body", true, None, vec![source("request_body", "x", None, None)]),
        ];
        let cookies = |_: &str| map(&[("tok", "fromcookie"), ("js", "fromcookie")]);
        let (storage, headers, extracted) = (map(&[("tok", "fromstorage")]), map(&[("csrf", "h")]), map(&[("js", "fromjs")]));
        let seen = Seen { cookies: &cookies, local_storage: &storage, headers: &headers, extracted: &extracted };
        let values = collect(&fields, STEP_URL, &seen);
        assert_eq!(values, map(&[("token", "fromstorage"), ("csrf", "h"), ("js", "fromjs")]));
        // Request bodies can't be read in a webview.
        assert_eq!(missing(&fields, &values), vec!["body"]);
    }

    #[test]
    fn request_headers_are_matched_by_name_and_url() {
        let src = source("request_header", "authorization", Some("discord\\.com/api"), None);
        assert_eq!(header_value(&src, &header("https://discord.com/api/v9/users/@me", "Authorization", "tok")), Some("tok"));
        assert_eq!(header_value(&src, &header("https://example.com/", "Authorization", "tok")), None);
        let other = source("request_header", "Missing", Some("discord\\.com/api"), None);
        assert_eq!(header_value(&other, &header("https://discord.com/api/", "Authorization", "tok")), None);

        let fields = vec![field("csrf", true, Some("^ajax"), vec![source("request_header", "Csrf-Token", Some("voyager"), None)])];
        let seen = [
            header("https://www.linkedin.com/voyager/api/me", "csrf-token", "ajax:1"),
            header("https://www.linkedin.com/other", "csrf-token", "ajax:2"),
            header("https://www.linkedin.com/voyager/api/x", "csrf-token", "nope"),
        ];
        assert_eq!(header_values(&fields, &seen), map(&[("csrf", "ajax:1")]));
        assert_eq!(header_names(&fields), vec!["csrf-token"]);
    }

    #[test]
    fn the_page_scripts_result_is_read() {
        let inner = r#"{"url":"https://x.com/feed","storage":{"a":"1","b":"x y"},"headers":[["https://x.com/api","Csrf","t"]],"extracted":{"c":"z","d":null,"e":3,"f":{"g":1}}}"#;
        let expected = PageSeen {
            url: "https://x.com/feed".into(),
            local_storage: map(&[("a", "1"), ("b", "x y")]),
            headers: vec![header("https://x.com/api", "Csrf", "t")],
            extracted: map(&[("c", "z"), ("e", "3")]),
        };
        // WebView2 gives the JSON of the script's string; WebKitGTK may give the string itself.
        assert_eq!(parse_page(&Value::String(inner.into()).to_string()), expected);
        assert_eq!(parse_page(inner), expected);
        assert_eq!(parse_page("null"), PageSeen::default());
        assert_eq!(parse_page("not json"), PageSeen::default());
    }

    #[test]
    fn the_scripts_carry_their_names_and_snippet_as_strings() {
        let script = page_script(&["a".into(), "b\"c".into()], Some("return {a: \"1\"}"));
        assert!(script.contains(r#"["a","b\"c"]"#));
        assert!(script.contains(r#"Promise.resolve(eval("return {a: \"1\"}"))"#));
        assert!(!page_script(&[], None).contains("eval("));
        assert!(init_script(&["authorization".into()]).contains(r#"var names=["authorization"]"#));
    }

    #[test]
    fn cookie_urls() {
        assert_eq!(cookie_url(&cookie("a", Some(".example.org")), STEP_URL), "https://example.org");
        assert_eq!(cookie_url(&cookie("a", None), STEP_URL), STEP_URL);
        let initial = InitialCookie {
            name: "n".into(),
            value: "v".into(),
            domain: Some(".x.com".into()),
            path: None,
            secure: true,
            http_only: true,
        };
        assert_eq!(initial_cookie_url(&initial, STEP_URL), "https://x.com");
    }

    #[test]
    fn patterns_are_unanchored_and_bad_ones_are_ignored() {
        assert!(matches(Some("feed"), "https://x.com/feed/"));
        assert!(!matches(Some("^feed"), "https://x.com/feed/"));
        assert!(matches(Some("("), "anything"));
        assert!(matches(None, ""));
    }

    #[test]
    fn discords_token_comes_from_its_api_requests() {
        let headers = [
            header("https://discord.com/login", "Authorization", "early"),
            header("https://discord.com/api/v9/x", "Authorization", "Bot abc"),
            header("https://discord.com/api/v9/users/@me", "authorization", "user.token"),
        ];
        assert_eq!(discord_token(&headers).as_deref(), Some("user.token"));
        assert_eq!(discord_token(&headers[..2]), None);
    }

    #[test]
    fn google_messages_needs_every_cookie_the_bridge_reads() {
        let mut cookies = map(&[("SID", "1"), ("HSID", "2"), ("OSID", "3"), ("SSID", "4"), ("APISID", "5"), ("X", "y")]);
        assert_eq!(google_messages_cookies(&cookies), None);
        cookies.insert("SAPISID".into(), "6".into());
        let found = google_messages_cookies(&cookies).unwrap();
        assert_eq!(found.len(), 6);
        assert!(!found.contains_key("X"));
        cookies.insert("__Secure-1PSIDTS".into(), "7".into());
        assert_eq!(google_messages_cookies(&cookies).unwrap()["__Secure-1PSIDTS"], "7");
        cookies.insert("SID".into(), String::new());
        assert_eq!(google_messages_cookies(&cookies), None);
    }
}
