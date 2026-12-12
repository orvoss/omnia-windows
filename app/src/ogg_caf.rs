//! Ogg Opus to Core Audio Format, for voice messages on macOS.
//!
//! Voice messages (WhatsApp, Telegram, Matrix) are almost all Opus in Ogg (`audio/ogg; codecs=opus`). WKWebView's
//! player (AVFoundation) has no Ogg demuxer, so it won't play them, but it does play Opus in a CAF file
//! (`audio/x-caf`) since macOS 11. This moves the same Opus packets from one container to the other: nothing is
//! decoded or re-encoded, so it's lossless and takes well under a millisecond for a voice message.
//!
//! Ogg is read as RFC 3533 and RFC 7845 lay it out: the first logical stream whose first packet is `OpusHead`, then
//! `OpusTags`, then audio packets, each one's length in samples (at 48 kHz) read from its TOC byte (RFC 6716, 3.1).
//! The CAF file is Apple's Core Audio Format 1.0: `desc`, `chan` (mono or stereo), `pakt` (each packet's size, and
//! its length when they differ, with the encoder's pre-skip as priming frames and the end trim from the last granule
//! position as remainder frames) and `data`, the packets one after another. `pakt` comes before `data`, so a player
//! has it without reading to the end. What CAF has no room for (the header's output gain) is left out.
//!
//! Only mono and stereo (channel mapping family 0) are remuxed: anything else is `None`, and the caller serves the
//! original bytes as before.

/// `OggS`, which every Ogg page starts with.
const CAPTURE: &[u8; 4] = b"OggS";
/// The fixed part of an Ogg page's header, before its segment table.
const PAGE_HEADER: usize = 27;
/// Header type flags: the page's first packet continues one from the last page, it's a stream's first page, its last.
const CONTINUED: u8 = 0x01;
const FIRST: u8 = 0x02;
const LAST: u8 = 0x04;
/// The longest an Opus packet may be, in samples at 48 kHz (120 ms).
const MAX_PACKET_FRAMES: u32 = 5760;
/// How far into a file [`is_ogg_opus`] looks for `OpusHead` when the type doesn't say Ogg.
const SNIFF: usize = 64 * 1024;

/// Whether `bytes` look like Ogg Opus: Ogg, with `OpusHead` near the start or a type that says Ogg or Opus. A file
/// this passes can still fail [`remux_ogg_opus_to_caf`] (Ogg Vorbis, say), which then says so.
pub fn is_ogg_opus(bytes: &[u8], mime: &str) -> bool {
    if !bytes.starts_with(CAPTURE) {
        return false;
    }
    let mime = mime.trim().to_ascii_lowercase();
    ["audio/ogg", "application/ogg", "audio/opus"].iter().any(|t| mime.starts_with(t))
        || bytes[..bytes.len().min(SNIFF)].windows(8).any(|w| w == b"OpusHead")
}

/// The CAF file holding `ogg`'s Opus audio, or `None` if it isn't well-formed mono or stereo Ogg Opus with any audio.
pub fn remux_ogg_opus_to_caf(ogg: &[u8]) -> Option<Vec<u8>> {
    demux(ogg).map(|opus| mux(&opus))
}

/// What `OpusHead` says that CAF needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Head {
    channels: u8,
    pre_skip: u16,
}

/// One audio packet: its size in bytes and length in samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Packet {
    size: usize,
    frames: u32,
}

/// An Ogg Opus stream's audio, ready to write as CAF.
#[derive(Debug)]
struct Opus {
    head: Head,
    /// The audio packets, one after another.
    data: Vec<u8>,
    packets: Vec<Packet>,
    /// Samples at the start that aren't audio (the encoder's pre-skip).
    priming: u64,
    /// Samples to play, after `priming`.
    valid: u64,
    /// Samples at the end that aren't audio (padding to fill the last packet).
    remainder: u64,
}

/// One Ogg page.
struct Page<'a> {
    header_type: u8,
    /// -1 when no packet ends on the page.
    granule: i64,
    serial: u32,
    lacing: &'a [u8],
    body: &'a [u8],
}

/// The page at the start of `bytes`, and its length.
fn page(bytes: &[u8]) -> Option<(Page<'_>, usize)> {
    if bytes.len() < PAGE_HEADER || !bytes.starts_with(CAPTURE) || bytes[4] != 0 {
        return None;
    }
    let segments = usize::from(bytes[26]);
    let lacing = bytes.get(PAGE_HEADER..PAGE_HEADER + segments)?;
    let body_start = PAGE_HEADER + segments;
    let body_len: usize = lacing.iter().map(|&l| usize::from(l)).sum();
    let body = bytes.get(body_start..body_start + body_len)?;
    let page = Page {
        header_type: bytes[5],
        granule: i64::from_le_bytes(bytes[6..14].try_into().ok()?),
        serial: u32::from_le_bytes(bytes[14..18].try_into().ok()?),
        lacing,
        body,
    };
    Some((page, body_start + body_len))
}

/// The Opus stream in `bytes`: its header and audio packets, and how many samples at each end aren't audio.
fn demux(bytes: &[u8]) -> Option<Opus> {
    let mut serial = None;
    let mut head = None;
    // Packets of the Opus stream seen so far: 0 is `OpusHead`, 1 `OpusTags`, then audio.
    let mut seen = 0usize;
    let mut partial = Vec::new();
    let mut data = Vec::new();
    let mut packets = Vec::new();
    // The granule position audio starts at (0 unless the stream was cut from a longer one), and the last one given.
    let mut start = None;
    let mut end = None;
    let mut at = 0;
    while at < bytes.len() {
        let (page, len) = page(&bytes[at..])?;
        at += len;
        match serial {
            Some(s) if s != page.serial => continue,
            Some(_) => {}
            None if page.header_type & FIRST != 0 && page.body.starts_with(b"OpusHead") => serial = Some(page.serial),
            // Another stream (video, say) multiplexed in, or not Opus at all.
            None => continue,
        }
        // A packet carried over must be continued, and a continued one must have been carried over: if not, part of
        // the stream is missing, and the broken packet is dropped.
        let mut orphan = page.header_type & CONTINUED != 0 && partial.is_empty();
        if page.header_type & CONTINUED == 0 {
            partial.clear();
        }
        let (mut offset, mut audio_frames, mut audio_ended) = (0, 0u64, false);
        for &lace in page.lacing {
            let lace = usize::from(lace);
            if !orphan {
                partial.extend_from_slice(&page.body[offset..offset + lace]);
            }
            offset += lace;
            if lace == 255 {
                continue;
            }
            if std::mem::take(&mut orphan) {
                continue;
            }
            let packet = std::mem::take(&mut partial);
            match seen {
                0 => head = Some(opus_head(&packet)?),
                1 if !packet.starts_with(b"OpusTags") => return None,
                1 => {}
                // An empty packet is a dropped frame, of no known length; there's nothing to keep.
                _ if packet.is_empty() => {}
                _ => {
                    let frames = packet_frames(&packet)?;
                    data.extend_from_slice(&packet);
                    packets.push(Packet { size: packet.len(), frames });
                    audio_frames += u64::from(frames);
                    audio_ended = true;
                }
            }
            seen += 1;
        }
        if audio_ended && page.granule >= 0 {
            if start.is_none() {
                // The first audio page's granule position counts its own packets: what's left is where audio starts.
                // On a last page, a smaller one is the end trimmed instead (RFC 7845, 4.5), so audio starts at 0.
                let first = u64::try_from(page.granule).unwrap_or(0);
                start = Some(if page.header_type & LAST != 0 { 0 } else { first.saturating_sub(audio_frames) });
            }
            end = Some(page.granule.unsigned_abs());
        }
        if page.header_type & LAST != 0 {
            break;
        }
    }
    let head = head?;
    if packets.is_empty() {
        return None;
    }
    let total: u64 = packets.iter().map(|p| u64::from(p.frames)).sum();
    let priming = u64::from(head.pre_skip).min(total);
    let played = match (start, end) {
        (Some(start), Some(end)) => end.saturating_sub(start),
        _ => total,
    };
    let valid = played.saturating_sub(priming).min(total - priming);
    Some(Opus { head, data, packets, priming, valid, remainder: total - priming - valid })
}

/// The header of an `OpusHead` packet, if it's one omnia can remux (mono or stereo, channel mapping family 0).
fn opus_head(packet: &[u8]) -> Option<Head> {
    if packet.len() < 19 || !packet.starts_with(b"OpusHead") {
        return None;
    }
    // Versions 1 to 15 are all read the same way; a higher major version isn't.
    let version = packet[8];
    let (channels, family) = (packet[9], packet[18]);
    if !(1..16).contains(&version) || !(1..=2).contains(&channels) || family != 0 {
        return None;
    }
    Some(Head { channels, pre_skip: u16::from_le_bytes([packet[10], packet[11]]) })
}

/// An Opus packet's length in samples at 48 kHz, from its TOC byte (RFC 6716, 3.1 and 3.2).
fn packet_frames(packet: &[u8]) -> Option<u32> {
    let toc = *packet.first()?;
    let config = usize::from(toc >> 3);
    let frame = match config {
        // SILK only: 10, 20, 40 and 60 ms.
        0..=11 => [480, 960, 1920, 2880][config % 4],
        // Hybrid: 10 and 20 ms.
        12..=15 => [480, 960][config % 2],
        // CELT only: 2.5, 5, 10 and 20 ms.
        _ => [120, 240, 480, 960][config % 4],
    };
    let count = match toc & 0x03 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(*packet.get(1)? & 0x3f),
    };
    let frames = frame * count;
    (count > 0 && frames <= MAX_PACKET_FRAMES).then_some(frames)
}

/// `opus` as a CAF file.
fn mux(opus: &Opus) -> Vec<u8> {
    let Opus { head, data, packets, priming, valid, remainder } = opus;
    let mut out = Vec::with_capacity(data.len() + packets.len() * 3 + 128);
    out.extend_from_slice(b"caff");
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());

    // Every packet the same length (20 ms, nearly always) says so once; otherwise each packet's length is in `pakt`.
    let first = packets[0].frames;
    let fixed = packets.iter().all(|p| p.frames == first).then_some(first);

    let mut desc = Vec::with_capacity(32);
    desc.extend_from_slice(&48_000f64.to_be_bytes());
    desc.extend_from_slice(b"opus");
    desc.extend_from_slice(&0u32.to_be_bytes()); // mFormatFlags
    desc.extend_from_slice(&0u32.to_be_bytes()); // mBytesPerPacket: they vary.
    desc.extend_from_slice(&fixed.unwrap_or(0).to_be_bytes()); // mFramesPerPacket
    desc.extend_from_slice(&u32::from(head.channels).to_be_bytes());
    desc.extend_from_slice(&0u32.to_be_bytes()); // mBitsPerChannel
    chunk(&mut out, b"desc", &desc);

    // kAudioChannelLayoutTag_Mono or _Stereo, no bitmap, no channel descriptions.
    let layout: u32 = if head.channels == 1 { (100 << 16) | 1 } else { (101 << 16) | 2 };
    let mut chan = Vec::with_capacity(12);
    chan.extend_from_slice(&layout.to_be_bytes());
    chan.extend_from_slice(&0u32.to_be_bytes());
    chan.extend_from_slice(&0u32.to_be_bytes());
    chunk(&mut out, b"chan", &chan);

    let mut pakt = Vec::with_capacity(24 + packets.len() * 3);
    pakt.extend_from_slice(&(packets.len() as i64).to_be_bytes());
    pakt.extend_from_slice(&(*valid as i64).to_be_bytes());
    pakt.extend_from_slice(&(*priming as i32).to_be_bytes());
    pakt.extend_from_slice(&(*remainder as i32).to_be_bytes());
    for packet in packets {
        push_varint(&mut pakt, packet.size as u64);
        if fixed.is_none() {
            push_varint(&mut pakt, u64::from(packet.frames));
        }
    }
    chunk(&mut out, b"pakt", &pakt);

    out.extend_from_slice(b"data");
    out.extend_from_slice(&(4 + data.len() as i64).to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes()); // mEditCount
    out.extend_from_slice(data);
    out
}

/// A CAF chunk: its type, its size (big-endian, as everything in CAF), then `body`.
fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(kind);
    out.extend_from_slice(&(body.len() as i64).to_be_bytes());
    out.extend_from_slice(body);
}

/// `value` as a CAF variable-length integer: 7 bits a byte, most significant first, the high bit set on all but the
/// last.
fn push_varint(out: &mut Vec<u8>, mut value: u64) {
    let mut bytes = [0u8; 10];
    let mut at = bytes.len() - 1;
    bytes[at] = (value & 0x7f) as u8;
    value >>= 7;
    while value > 0 {
        at -= 1;
        bytes[at] = 0x80 | (value & 0x7f) as u8;
        value >>= 7;
    }
    out.extend_from_slice(&bytes[at..]);
}

/// Ogg Opus files made up for tests, here and in `stream_http`.
#[cfg(test)]
pub(super) mod test_ogg {
    use super::{FIRST, LAST};

    /// One Ogg page, from the pieces of packets on it: each piece's bytes, and whether its packet ends on this page.
    /// (The CRC is left at 0: it isn't checked.)
    pub fn page(header_type: u8, granule: i64, serial: u32, sequence: u32, pieces: &[(&[u8], bool)]) -> Vec<u8> {
        let mut lacing = Vec::new();
        let mut body = Vec::new();
        for (bytes, ends) in pieces {
            let mut left = bytes.len();
            while left >= 255 {
                lacing.push(255);
                left -= 255;
            }
            if *ends {
                lacing.push(left as u8);
            } else {
                assert_eq!(left, 0, "a piece that doesn't end must fill whole segments");
            }
            body.extend_from_slice(bytes);
        }
        assert!(lacing.len() <= 255);
        let mut out = b"OggS".to_vec();
        out.push(0);
        out.push(header_type);
        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(&serial.to_le_bytes());
        out.extend_from_slice(&sequence.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.push(lacing.len() as u8);
        out.extend_from_slice(&lacing);
        out.extend_from_slice(&body);
        out
    }

    pub fn head(channels: u8, pre_skip: u16) -> Vec<u8> {
        let mut head = b"OpusHead".to_vec();
        head.extend_from_slice(&[1, channels]);
        head.extend_from_slice(&pre_skip.to_le_bytes());
        head.extend_from_slice(&48_000u32.to_le_bytes());
        head.extend_from_slice(&0i16.to_le_bytes());
        head.push(0);
        head
    }

    pub fn tags() -> Vec<u8> {
        let mut tags = b"OpusTags".to_vec();
        tags.extend_from_slice(&5u32.to_le_bytes());
        tags.extend_from_slice(b"omnia");
        tags.extend_from_slice(&0u32.to_le_bytes());
        tags
    }

    /// An audio packet of `len` bytes: `toc`, then `fill`.
    pub fn packet(toc: u8, len: usize, fill: u8) -> Vec<u8> {
        let mut packet = vec![fill; len];
        packet[0] = toc;
        packet
    }

    /// A whole stream: header pages, then a page for each list of packets with its granule position, the last
    /// marked as the end.
    pub fn stream(serial: u32, channels: u8, pre_skip: u16, pages: &[(Vec<Vec<u8>>, i64)]) -> Vec<u8> {
        let mut out = page(FIRST, 0, serial, 0, &[(&head(channels, pre_skip), true)]);
        out.extend(page(0, 0, serial, 1, &[(&tags(), true)]));
        for (i, (packets, granule)) in pages.iter().enumerate() {
            let pieces: Vec<(&[u8], bool)> = packets.iter().map(|p| (p.as_slice(), true)).collect();
            let header_type = if i + 1 == pages.len() { LAST } else { 0 };
            out.extend(page(header_type, *granule, serial, i as u32 + 2, &pieces));
        }
        out
    }

    /// A mono voice message of `count` 20 ms CELT packets, 20 to a page, 312 samples of pre-skip and the last
    /// 100 samples trimmed.
    pub fn voice(count: usize) -> Vec<u8> {
        let packets: Vec<Vec<u8>> = (0..count).map(|i| packet(0xF8, 40 + i % 7, i as u8)).collect();
        let mut pages = Vec::new();
        let mut granule = 0;
        for chunk in packets.chunks(20) {
            granule += 960 * chunk.len() as i64;
            pages.push((chunk.to_vec(), granule));
        }
        pages.last_mut().unwrap().1 -= 100;
        stream(0x1234, 1, 312, &pages)
    }
}

#[cfg(test)]
mod tests {
    use super::test_ogg::{head, packet, page, stream, tags, voice};
    use super::*;

    /// CAF's chunks after its file header: type and body.
    fn chunks(caf: &[u8]) -> Vec<([u8; 4], &[u8])> {
        assert_eq!(&caf[..8], b"caff\x00\x01\x00\x00");
        let mut out = Vec::new();
        let mut at = 8;
        while at < caf.len() {
            let kind: [u8; 4] = caf[at..at + 4].try_into().unwrap();
            let size = i64::from_be_bytes(caf[at + 4..at + 12].try_into().unwrap()) as usize;
            out.push((kind, &caf[at + 12..at + 12 + size]));
            at += 12 + size;
        }
        assert_eq!(at, caf.len());
        out
    }

    fn chunk<'a>(caf: &'a [u8], kind: &[u8; 4]) -> &'a [u8] {
        chunks(caf).into_iter().find(|(k, _)| k == kind).map(|(_, body)| body).unwrap()
    }

    fn be_u32(bytes: &[u8], at: usize) -> u32 {
        u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    /// `pakt`'s header (packets, valid, priming, remainder) and its variable-length integers.
    fn pakt(caf: &[u8]) -> (i64, i64, i32, i32, Vec<u64>) {
        let body = chunk(caf, b"pakt");
        let header = (
            i64::from_be_bytes(body[0..8].try_into().unwrap()),
            i64::from_be_bytes(body[8..16].try_into().unwrap()),
            i32::from_be_bytes(body[16..20].try_into().unwrap()),
            i32::from_be_bytes(body[20..24].try_into().unwrap()),
        );
        let mut values = Vec::new();
        let mut value = 0u64;
        for &b in &body[24..] {
            value = (value << 7) | u64::from(b & 0x7f);
            if b & 0x80 == 0 {
                values.push(std::mem::take(&mut value));
            }
        }
        (header.0, header.1, header.2, header.3, values)
    }

    #[test]
    fn varints_are_seven_bits_a_byte_most_significant_first() {
        let encode = |v| {
            let mut out = Vec::new();
            push_varint(&mut out, v);
            out
        };
        assert_eq!(encode(0), [0x00]);
        assert_eq!(encode(127), [0x7f]);
        assert_eq!(encode(128), [0x81, 0x00]);
        assert_eq!(encode(300), [0x82, 0x2c]);
        assert_eq!(encode(16_383), [0xff, 0x7f]);
        assert_eq!(encode(16_384), [0x81, 0x80, 0x00]);
        assert_eq!(encode(u64::MAX).len(), 10);
    }

    #[test]
    fn packet_lengths_come_from_the_toc() {
        // SILK narrowband 10, 20, 40, 60 ms.
        assert_eq!(packet_frames(&[0 << 3]), Some(480));
        assert_eq!(packet_frames(&[1 << 3]), Some(960));
        assert_eq!(packet_frames(&[2 << 3]), Some(1920));
        assert_eq!(packet_frames(&[3 << 3]), Some(2880));
        // SILK wideband 20 ms, hybrid 10 and 20 ms.
        assert_eq!(packet_frames(&[9 << 3]), Some(960));
        assert_eq!(packet_frames(&[12 << 3]), Some(480));
        assert_eq!(packet_frames(&[15 << 3]), Some(960));
        // CELT 2.5, 5, 10, 20 ms.
        assert_eq!(packet_frames(&[28 << 3]), Some(120));
        assert_eq!(packet_frames(&[29 << 3]), Some(240));
        assert_eq!(packet_frames(&[30 << 3]), Some(480));
        assert_eq!(packet_frames(&[31 << 3]), Some(960));
        // Two frames, equal or not.
        assert_eq!(packet_frames(&[(31 << 3) | 1]), Some(1920));
        assert_eq!(packet_frames(&[(31 << 3) | 2, 0]), Some(1920));
        // Any number, up to 120 ms.
        assert_eq!(packet_frames(&[(31 << 3) | 3, 6]), Some(5760));
        assert_eq!(packet_frames(&[(28 << 3) | 3, 0x80 | 48]), Some(5760));
        assert_eq!(packet_frames(&[(31 << 3) | 3, 7]), None);
        assert_eq!(packet_frames(&[(31 << 3) | 3, 0]), None);
        assert_eq!(packet_frames(&[(31 << 3) | 3]), None);
        assert_eq!(packet_frames(&[]), None);
    }

    #[test]
    fn detects_ogg_opus() {
        let ogg = voice(3);
        assert!(is_ogg_opus(&ogg, "audio/ogg"));
        assert!(is_ogg_opus(&ogg, "application/octet-stream"));
        assert!(is_ogg_opus(b"OggS but no head", "audio/ogg; codecs=opus"));
        assert!(is_ogg_opus(b"OggS but no head", "Audio/Opus"));
        assert!(!is_ogg_opus(b"OggS but no head", "video/mp4"));
        assert!(!is_ogg_opus(b"ID3 OpusHead", "audio/ogg"));
        assert!(!is_ogg_opus(b"", "audio/ogg"));
    }

    #[test]
    fn mono_voice_message_of_fixed_length_packets() {
        let ogg = voice(45);
        let caf = remux_ogg_opus_to_caf(&ogg).unwrap();
        let kinds: Vec<[u8; 4]> = chunks(&caf).iter().map(|(k, _)| *k).collect();
        assert_eq!(kinds, [*b"desc", *b"chan", *b"pakt", *b"data"]);

        let desc = chunk(&caf, b"desc");
        assert_eq!(desc.len(), 32);
        assert_eq!(f64::from_be_bytes(desc[0..8].try_into().unwrap()), 48_000.0);
        assert_eq!(&desc[8..12], b"opus");
        assert_eq!(be_u32(desc, 12), 0, "flags");
        assert_eq!(be_u32(desc, 16), 0, "bytes per packet");
        assert_eq!(be_u32(desc, 20), 960, "frames per packet");
        assert_eq!(be_u32(desc, 24), 1, "channels");
        assert_eq!(be_u32(desc, 28), 0, "bits per channel");

        assert_eq!(chunk(&caf, b"chan"), [0, 100, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);

        let total = 45 * 960;
        let (packets, valid, priming, remainder, sizes) = pakt(&caf);
        assert_eq!(packets, 45);
        assert_eq!(priming, 312);
        assert_eq!(remainder, 100);
        assert_eq!(valid, total - 312 - 100);
        let expected: Vec<u64> = (0..45).map(|i| 40 + i % 7).collect();
        assert_eq!(sizes, expected, "sizes alone when every packet is as long");

        let data = chunk(&caf, b"data");
        assert_eq!(&data[..4], &[0; 4], "edit count");
        let packets: Vec<u8> = (0..45usize).flat_map(|i| packet(0xF8, 40 + i % 7, i as u8)).collect();
        assert_eq!(&data[4..], packets.as_slice());
    }

    #[test]
    fn stereo_of_mixed_packet_lengths() {
        let mut three = packet(0xFB, 300, 3);
        three[1] = 3;
        let packets = [packet(0xFC, 30, 1), packet(0xF0, 20, 2), three, packet(0x08, 25, 4), packet(0xF9, 10, 5)];
        // 20 ms, 10 ms, 3 x 20 ms, SILK 20 ms, 2 x 20 ms.
        let frames = [960u64, 480, 2880, 960, 1920];
        let total: u64 = frames.iter().sum();
        let ogg = stream(7, 2, 120, &[(packets[..2].to_vec(), 1440), (packets[2..].to_vec(), total as i64)]);
        let caf = remux_ogg_opus_to_caf(&ogg).unwrap();

        let desc = chunk(&caf, b"desc");
        assert_eq!(be_u32(desc, 20), 0, "frames per packet vary");
        assert_eq!(be_u32(desc, 24), 2);
        assert_eq!(chunk(&caf, b"chan"), [0, 101, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]);

        let (count, valid, priming, remainder, values) = pakt(&caf);
        assert_eq!((count, valid, priming, remainder), (5, total as i64 - 120, 120, 0));
        let expected: Vec<u64> = packets.iter().zip(frames).flat_map(|(p, f)| [p.len() as u64, f]).collect();
        assert_eq!(values, expected, "size then length for each packet");
        assert_eq!(&chunk(&caf, b"data")[4..], packets.concat().as_slice());
    }

    #[test]
    fn packets_spanning_pages() {
        let big = packet(0xF8, 700, 9);
        let small = packet(0xF8, 50, 8);
        let serial = 99;
        let mut ogg = page(FIRST, 0, serial, 0, &[(&head(1, 0), true)]);
        // Tags spanning two pages.
        let mut long_tags = tags();
        long_tags.resize(510 + 17, b'x');
        ogg.extend(page(0, -1, serial, 1, &[(&long_tags[..510], false)]));
        ogg.extend(page(CONTINUED, 0, serial, 2, &[(&long_tags[510..], true)]));
        // `small`, then `big` begun; no packet ends after `small`'s, so the granule counts just it.
        ogg.extend(page(0, 960, serial, 3, &[(&small, true), (&big[..255], false)]));
        // A page with nothing ending on it.
        ogg.extend(page(CONTINUED, -1, serial, 4, &[(&big[255..510], false)]));
        ogg.extend(page(CONTINUED | LAST, 1920, serial, 5, &[(&big[510..], true)]));

        let caf = remux_ogg_opus_to_caf(&ogg).unwrap();
        let (count, valid, priming, remainder, sizes) = pakt(&caf);
        assert_eq!((count, valid, priming, remainder), (2, 1920, 0, 0));
        assert_eq!(sizes, [50, 700]);
        assert_eq!(&chunk(&caf, b"data")[4..], [small, big].concat().as_slice());
    }

    #[test]
    fn exactly_255_byte_packets_end_with_an_empty_segment() {
        let p = packet(0xF8, 255, 1);
        let ogg = stream(1, 1, 0, &[(vec![p.clone(), p.clone()], 1920)]);
        let caf = remux_ogg_opus_to_caf(&ogg).unwrap();
        assert_eq!(pakt(&caf).4, [255, 255]);
    }

    #[test]
    fn other_streams_multiplexed_in_are_left_out() {
        let opus = 5;
        let mut ogg = page(FIRST, 0, 1, 0, &[(b"\x80theora", true)]);
        ogg.extend(page(FIRST, 0, opus, 0, &[(&head(1, 0), true)]));
        ogg.extend(page(0, 0, opus, 1, &[(&tags(), true)]));
        ogg.extend(page(0, 0, 1, 1, &[(b"video", true)]));
        ogg.extend(page(LAST, 960, opus, 2, &[(&packet(0xF8, 10, 3), true)]));
        ogg.extend(page(LAST, 0, 1, 2, &[(b"more video", true)]));
        let caf = remux_ogg_opus_to_caf(&ogg).unwrap();
        assert_eq!(&chunk(&caf, b"data")[4..], packet(0xF8, 10, 3).as_slice());
    }

    #[test]
    fn stream_cut_from_a_longer_one_starts_where_its_granule_says() {
        // The first audio page ends at 10 000, after two 960-sample packets: audio starts at 8 080.
        let p = || packet(0xF8, 20, 0);
        let ogg = stream(3, 1, 0, &[(vec![p(), p()], 10_000), (vec![p(), p()], 10_000 + 1920 - 500)]);
        let (count, valid, priming, remainder, _) = pakt(&remux_ogg_opus_to_caf(&ogg).unwrap());
        assert_eq!((count, valid, priming, remainder), (4, 4 * 960 - 500, 0, 500));
    }

    #[test]
    fn a_single_page_trims_its_end() {
        let p = || packet(0xF8, 20, 0);
        let ogg = stream(3, 1, 312, &[(vec![p(), p(), p()], 2880 - 700)]);
        let (_, valid, priming, remainder, _) = pakt(&remux_ogg_opus_to_caf(&ogg).unwrap());
        assert_eq!((valid, priming, remainder), (2880 - 700 - 312, 312, 700));
    }

    #[test]
    fn pre_skip_longer_than_the_audio_leaves_nothing_to_play() {
        let ogg = stream(3, 1, 5000, &[(vec![packet(0xF8, 20, 0)], 960)]);
        let (_, valid, priming, remainder, _) = pakt(&remux_ogg_opus_to_caf(&ogg).unwrap());
        assert_eq!((valid, priming, remainder), (0, 960, 0));
    }

    #[test]
    fn empty_packets_are_skipped() {
        let ogg = stream(3, 1, 0, &[(vec![packet(0xF8, 20, 1), Vec::new(), packet(0xF8, 20, 2)], 1920)]);
        assert_eq!(pakt(&remux_ogg_opus_to_caf(&ogg).unwrap()).0, 2);
    }

    #[test]
    fn whatever_is_not_well_formed_is_none() {
        let ogg = voice(30);
        // Truncated, inside a page or inside the header.
        assert!(remux_ogg_opus_to_caf(&ogg[..ogg.len() - 5]).is_none());
        assert!(remux_ogg_opus_to_caf(&ogg[..20]).is_none());
        // Garbage between pages (after the last one, it's never read).
        let mut garbage = stream(1, 1, 0, &[]);
        garbage.extend_from_slice(b"junk");
        garbage.extend(page(LAST, 960, 1, 2, &[(&packet(0xF8, 10, 0), true)]));
        assert!(remux_ogg_opus_to_caf(&garbage).is_none());
        let mut trailing = ogg.clone();
        trailing.extend_from_slice(b"junk");
        assert!(remux_ogg_opus_to_caf(&trailing).is_some());
        // No audio.
        assert!(remux_ogg_opus_to_caf(&stream(1, 1, 0, &[])).is_none());
        // Not Opus (Vorbis), or no tags.
        let mut vorbis = page(FIRST, 0, 1, 0, &[(b"\x01vorbis", true)]);
        vorbis.extend(page(LAST, 0, 1, 1, &[(b"audio", true)]));
        assert!(remux_ogg_opus_to_caf(&vorbis).is_none());
        let mut untagged = page(FIRST, 0, 1, 0, &[(&head(1, 0), true)]);
        untagged.extend(page(LAST, 960, 1, 1, &[(&packet(0xF8, 10, 0), true)]));
        assert!(remux_ogg_opus_to_caf(&untagged).is_none());
        // An invalid packet length.
        assert!(remux_ogg_opus_to_caf(&stream(1, 1, 0, &[(vec![vec![0xFB, 0]], 960)])).is_none());
        // Not Ogg.
        assert!(remux_ogg_opus_to_caf(b"ID3\x04").is_none());
        assert!(remux_ogg_opus_to_caf(b"").is_none());
    }

    #[test]
    fn only_mono_and_stereo_are_remuxed() {
        let audio = || vec![(vec![packet(0xF8, 10, 0)], 960)];
        assert!(remux_ogg_opus_to_caf(&stream(1, 1, 0, &audio())).is_some());
        assert!(remux_ogg_opus_to_caf(&stream(1, 2, 0, &audio())).is_some());
        assert!(remux_ogg_opus_to_caf(&stream(1, 6, 0, &audio())).is_none());
        // Channel mapping family 1 (surround) carries several Opus streams in a packet.
        let mut surround = head(2, 0);
        *surround.last_mut().unwrap() = 1;
        surround.extend_from_slice(&[1, 1, 0, 1]);
        let mut ogg = page(FIRST, 0, 1, 0, &[(&surround, true)]);
        ogg.extend(page(0, 0, 1, 1, &[(&tags(), true)]));
        ogg.extend(page(LAST, 960, 1, 2, &[(&packet(0xF8, 10, 0), true)]));
        assert!(remux_ogg_opus_to_caf(&ogg).is_none());
    }

    #[test]
    fn orphaned_continuation_is_dropped() {
        // A stream picked up mid-packet: the first audio page continues a packet that isn't there.
        let serial = 4;
        let mut ogg = page(FIRST, 0, serial, 0, &[(&head(1, 0), true)]);
        ogg.extend(page(0, 0, serial, 1, &[(&tags(), true)]));
        ogg.extend(page(CONTINUED | LAST, 960, serial, 7, &[(b"lost tail", true), (&packet(0xF8, 10, 1), true)]));
        let caf = remux_ogg_opus_to_caf(&ogg).unwrap();
        assert_eq!(&chunk(&caf, b"data")[4..], packet(0xF8, 10, 1).as_slice());
    }
}
