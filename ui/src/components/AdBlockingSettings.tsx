import { For, Show, createResource } from "solid-js";
import { core, errorText, type AdReason, type AdSettings } from "../lib/core";
import { session } from "../lib/session";

const DEFAULT: AdSettings = { reported: [], notAds: [], hideMarked: true };

/** The synced ad settings (account data `reported_ads`), or the defaults until they arrive. */
export function adSettings(): AdSettings {
  const value = session.settings.reported_ads as Partial<AdSettings> | undefined;
  return { ...DEFAULT, ...value };
}

export function reasonText(reason: AdReason): string {
  switch (reason.type) {
    case "marked":
      return `Marked "${reason.marker}"`;
    case "reported":
      return "You reported it";
    case "likeReported":
      return "Like an ad you reported";
    case "reportedLink":
      return `Links to ${reason.link}`;
  }
}

/** Settings' "Ad blocking", like the phone's: whether posts marked as ads are hidden, the ads hidden lately (to say
 * one isn't an ad), and the ads the user reported (newest first; removing one shows messages like it again). */
export function AdBlockingSettings(props: { onError: (text: string) => void }) {
  const [recent, { refetch }] = createResource(() => core.recentlyHiddenAds());
  const fail = (e: unknown) => props.onError(errorText(e));
  const reported = () => [...adSettings().reported].reverse();

  return (
    <>
      <section>
        <div class="settings-group">
          <label class="settings-switch" id="setting-ads-hide">
            <span class="settings-switch-text">
              Hide Posts Marked as Ads
              <small>Telegram posts with #ad, #реклама, an erid or a note that they're sponsored.</small>
            </span>
            <input
              type="checkbox"
              role="switch"
              checked={adSettings().hideMarked}
              onChange={(e) =>
                core
                  .changeSettings({
                    type: "setHideMarkedAds",
                    hide: e.currentTarget.checked,
                  })
                  .catch(fail)
              }
            />
          </label>
        </div>
        <p class="settings-note">Synced with omnia on your other devices, which hide the same ads.</p>
      </section>
      <section>
        <h3 id="setting-ads-recent">Recently Hidden</h3>
        <Show when={(recent() ?? []).length > 0} fallback={<p class="settings-note">No ads hidden in the chats you opened since omnia started.</p>}>
          <div class="settings-group">
            <For each={recent()}>
              {(ad) => (
                <div class="settings-ad">
                  <span class="settings-switch-text">
                    <span class="settings-ad-text">{ad.text || "A photo or file"}</span>
                    <small>
                      {ad.sender} · {reasonText(ad.reason)}
                    </small>
                  </span>
                  <button
                    class="button secondary"
                    onClick={() =>
                      core
                        .changeSettings({
                          type: "notAnAd",
                          eventId: ad.eventId,
                        })
                        .then(refetch, fail)
                    }
                  >
                    Not an ad
                  </button>
                </div>
              )}
            </For>
          </div>
        </Show>
      </section>
      <section>
        <h3 id="setting-ads-reported">Ads You Reported</h3>
        <Show
          when={reported().length > 0}
          fallback={<p class="settings-note">You haven't reported any ads. Right-click a message and choose "Report as ad".</p>}
        >
          <div class="settings-group">
            <For each={reported()}>
              {(ad) => (
                <div class="settings-ad">
                  <span class="settings-switch-text">
                    <span class="settings-ad-text">{ad.text || "A photo or file"}</span>
                    <Show when={ad.links.length > 0}>
                      <small>Links: {ad.links.join(", ")}</small>
                    </Show>
                  </span>
                  <button
                    class="button secondary"
                    onClick={() =>
                      core
                        .changeSettings({
                          type: "removeReportedAd",
                          at: ad.at,
                          text: ad.text,
                        })
                        .catch(fail)
                    }
                  >
                    Remove
                  </button>
                </div>
              )}
            </For>
          </div>
        </Show>
      </section>
    </>
  );
}
