import { For, Show, createEffect, createMemo, createResource, createSignal, on } from "solid-js";
import { core, errorText, type AdReason, type AdSettings } from "../lib/core";
import { session } from "../lib/session";
import { Icon } from "./Icon";

const DEFAULT: AdSettings = { reported: [], notAds: [], hideMarked: true };

type AdMenu = null | "recent" | "reported";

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

export function countLabel(count: number, singular: string, plural: string): string {
  return count === 1 ? `1 ${singular}` : `${count} ${plural}`;
}

/**
 * Settings' "Ad Blocking": whether posts marked as ads are hidden, and dedicated sub-menus for recently hidden ads
 * (to mark false positives) and ads the user reported (so the main page stays uncluttered until clicked into).
 */
export function AdBlockingSettings(props: { onError: (text: string) => void; resetKey?: number }) {
  const [recent, { refetch }] = createResource(() => core.recentlyHiddenAds());
  const [menu, setMenu] = createSignal<AdMenu>(null);
  const [filter, setFilter] = createSignal("");
  const fail = (e: unknown) => props.onError(errorText(e));

  const recentList = () => recent() ?? [];
  const reported = createMemo(() => [...adSettings().reported].reverse());
  const filteredReported = createMemo(() => {
    const q = filter().trim().toLowerCase();
    if (!q) return reported();
    return reported().filter(
      (ad) => ad.text.toLowerCase().includes(q) || ad.links.some((link) => link.toLowerCase().includes(q)),
    );
  });

  createEffect(
    on(
      () => props.resetKey,
      () => {
        setMenu(null);
        setFilter("");
      },
      { defer: true },
    ),
  );

  function goBack() {
    setMenu(null);
    setFilter("");
  }

  return (
    <Show
      when={menu() === null}
      fallback={
        <section class="settings-subpage">
          <div class="settings-subpage-head">
            <button
              type="button"
              class="settings-subpage-back"
              data-settings-subpage-back=""
              onClick={goBack}
            >
              <Icon name="back" size={16} />
              Ad Blocking
            </button>
          </div>

          <Show when={menu() === "recent"}>
            <div class="settings-subpage-title">
              <h3>Recently Hidden</h3>
              <span class="settings-count-pill">{recentList().length}</span>
            </div>
            <p class="settings-note settings-lead">
              Messages hidden in the chats you opened since omnia started. Mark one as not an ad to show it again.
            </p>
            <Show
              when={recentList().length > 0}
              fallback={<p class="settings-note">No ads hidden in the chats you opened since omnia started.</p>}
            >
              <div class="settings-group">
                <For each={recentList()}>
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
          </Show>

          <Show when={menu() === "reported"}>
            <div class="settings-subpage-title">
              <h3>Ads You Reported</h3>
              <span class="settings-count-pill">{reported().length}</span>
            </div>
            <p class="settings-note settings-lead">
              Messages matching these are hidden across all your devices. Remove one to show similar messages again.
            </p>
            <Show when={reported().length > 5}>
              <div class="settings-subpage-filter">
                <Icon name="search" size={15} />
                <input
                  type="text"
                  class="field"
                  placeholder="Filter reported ads…"
                  aria-label="Filter reported ads"
                  value={filter()}
                  onInput={(e) => setFilter(e.currentTarget.value)}
                />
                <Show when={filter() !== ""}>
                  <button
                    type="button"
                    class="icon-button settings-subpage-filter-clear"
                    aria-label="Clear filter"
                    onClick={() => setFilter("")}
                  >
                    <Icon name="close" size={13} />
                  </button>
                </Show>
              </div>
            </Show>
            <Show
              when={reported().length > 0}
              fallback={<p class="settings-note">You haven't reported any ads. Right-click a message and choose "Report as ad".</p>}
            >
              <Show
                when={filteredReported().length > 0}
                fallback={<p class="settings-note">No reported ads match "{filter().trim()}".</p>}
              >
                <div class="settings-group">
                  <For each={filteredReported()}>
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
            </Show>
          </Show>
        </section>
      }
    >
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
        <h3>Hidden and Reported Ads</h3>
        <div class="settings-group">
          <button type="button" class="settings-menu-row" id="setting-ads-recent" onClick={() => setMenu("recent")}>
            <span class="settings-switch-text">
              Recently Hidden
              <small>
                {recentList().length > 0
                  ? `${countLabel(recentList().length, "message", "messages")} hidden since omnia started. Click to review.`
                  : "No ads hidden in the chats you opened since omnia started."}
              </small>
            </span>
            <span class="settings-menu-row-end">
              <span class="settings-count-pill">{recentList().length}</span>
              <span class="settings-chevron" aria-hidden="true">
                <Icon name="chevronRight" size={16} />
              </span>
            </span>
          </button>
          <button type="button" class="settings-menu-row" id="setting-ads-reported" onClick={() => setMenu("reported")}>
            <span class="settings-switch-text">
              Ads You Reported
              <small>
                {reported().length > 0
                  ? `${countLabel(reported().length, "reported ad", "reported ads")}. Click to view or remove.`
                  : 'None yet. Right-click a message and choose "Report as ad".'}
              </small>
            </span>
            <span class="settings-menu-row-end">
              <span class="settings-count-pill">{reported().length}</span>
              <span class="settings-chevron" aria-hidden="true">
                <Icon name="chevronRight" size={16} />
              </span>
            </span>
          </button>
        </div>
      </section>
    </Show>
  );
}
