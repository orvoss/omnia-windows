import { For, Match, Show, Switch, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import { closeContextMenu, type ContextMenuState, type MenuItem } from "../lib/overlays";
import { inSafeTriangle, placeMenu, placeSubmenu, stepIndex, type Point } from "../lib/menuNav";
import { Icon } from "./Icon";

/** How long the pointer rests on a submenu's item before the submenu opens (ms). */
const OPEN_DELAY_MS = 180;
/** How long the menu waits before following the pointer to another item while the pointer is on its way into an open submenu (ms). */
const SWITCH_DELAY_MS = 320;

/**
 * The right-click menu. An item of kind "submenu" opens another menu beside it: on hover after a short delay (and
 * the pointer may cut across the other items on its way into it), or with Right arrow or Enter. Left arrow or Esc
 * closes the deepest submenu, and Esc with none open closes the menu. Up and Down move in the menu that has focus.
 * `trail` holds, for each open submenu, the index of the item that opened it.
 */
export function ContextMenu(props: { menu: ContextMenuState }) {
  const [trail, setTrail] = createSignal<number[]>([]);
  const panels: HTMLDivElement[] = [];
  let pending: ReturnType<typeof setTimeout> | undefined;
  /** Where the pointer left the item that owns the open submenu: the tip of the safe triangle. */
  let leftAt: Point = { x: 0, y: 0 };
  onCleanup(() => clearTimeout(pending));

  // The open menus, outermost first. The arrays are the ones in the items, so a menu that stays open keeps its element.
  const levels = createMemo(() => {
    const out: MenuItem[][] = [props.menu.items];
    for (const i of trail()) {
      const entry = out[out.length - 1][i];
      if (entry?.kind !== "submenu") break;
      out.push(entry.items);
    }
    return out;
  });

  const buttonsOf = (level: number) => [...(panels[level]?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
  const itemButton = (level: number, index: number) => panels[level]?.querySelector<HTMLButtonElement>(`[data-index="${index}"]`) ?? undefined;
  /** The menu that has focus (the deepest one when none has). */
  function activeLevel(): number {
    const active = document.activeElement;
    const at = panels.slice(0, levels().length).findIndex((p) => p?.contains(active));
    return at < 0 ? levels().length - 1 : at;
  }

  function openSub(level: number, index: number, focus: boolean) {
    clearTimeout(pending);
    setTrail([...trail().slice(0, level), index]);
    if (focus) queueMicrotask(() => buttonsOf(level + 1)[0]?.focus());
  }
  /** Closes the deepest submenu and puts focus back on its item; false when none is open. */
  function closeDeepest(): boolean {
    const t = trail();
    if (t.length === 0) return false;
    clearTimeout(pending);
    setTrail(t.slice(0, -1));
    itemButton(t.length - 1, t[t.length - 1])?.focus();
    return true;
  }

  function hover(level: number, index: number, isSubmenu: boolean, e: MouseEvent) {
    clearTimeout(pending);
    (e.currentTarget as HTMLElement).focus({ preventScroll: true });
    const t = trail();
    if (t[level] === index) return setTrail(t.slice(0, level + 1));
    const apply = () => setTrail(isSubmenu ? [...trail().slice(0, level), index] : trail().slice(0, level));
    const later = () => (pending = setTimeout(apply, isSubmenu ? OPEN_DELAY_MS : 0));
    const sub = t.length > level ? panels[level + 1] : undefined;
    if (!sub) return isSubmenu ? later() : apply();
    // A submenu is open: a pointer heading for it, over the items on the way, doesn't close it.
    const box = sub.getBoundingClientRect();
    const parent = panels[level].getBoundingClientRect();
    const side = box.left >= parent.left ? "right" : "left";
    if (inSafeTriangle({ x: e.clientX, y: e.clientY }, leftAt, box, side)) pending = setTimeout(apply, SWITCH_DELAY_MS);
    else if (isSubmenu) later();
    else apply();
  }

  // Esc closes the deepest menu, and nothing else gets it; the arrows move and open and close submenus.
  function onKeyDown(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const level = activeLevel();
    const active = document.activeElement as HTMLElement | null;
    const asksToOpen = (e.key === "ArrowRight" || e.key === "Enter" || e.key === " ") && active?.dataset.submenu === "true" && panels[level]?.contains(active);
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      if (!closeDeepest()) closeContextMenu();
    } else if (e.key === "ArrowLeft") {
      if (closeDeepest()) {
        e.preventDefault();
        e.stopPropagation();
      }
    } else if (asksToOpen) {
      e.preventDefault();
      e.stopPropagation();
      openSub(level, Number(active!.dataset.index), true);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const buttons = buttonsOf(level);
      const next = stepIndex(buttons.indexOf(active as HTMLButtonElement), buttons.length, e.key === "ArrowDown" ? 1 : -1);
      buttons[next]?.focus();
      clearTimeout(pending);
      if (trail().length > level) setTrail(trail().slice(0, level));
    }
  }
  window.addEventListener("keydown", onKeyDown, true);
  onCleanup(() => window.removeEventListener("keydown", onKeyDown, true));

  function Panel(panel: { items: MenuItem[]; level: number }) {
    let element!: HTMLDivElement;
    const [position, setPosition] = createSignal({ left: props.menu.x, top: props.menu.y });
    const hasIcons = createMemo(() => panel.items.some((e) => (e.kind === "item" || e.kind === "submenu") && !!e.icon));

    // The first menu opens where the click was, the others beside their item; moved inside the window if they would overflow.
    onMount(() => {
      // Not getBoundingClientRect: the opening animation starts with the menu scaled down.
      const size = { width: element.offsetWidth, height: element.offsetHeight };
      const win = { width: window.innerWidth, height: window.innerHeight };
      const owner = panel.level > 0 ? itemButton(panel.level - 1, trail()[panel.level - 1]) : undefined;
      if (owner) setPosition(placeSubmenu(owner.getBoundingClientRect(), size, win));
      else setPosition(placeMenu({ x: props.menu.x, y: props.menu.y }, size, win, props.menu.align));
      if (panel.level === 0) element.querySelector<HTMLButtonElement>("button")?.focus();
    });

    return (
      <div
        class="context-menu"
        classList={{ "align-right": panel.level === 0 && props.menu.align === "right" }}
        role="menu"
        ref={(el) => (panels[panel.level] = element = el)}
        style={{ left: `${position().left}px`, top: `${position().top}px` }}
        onMouseEnter={() => clearTimeout(pending)}
        // An open submenu would stay behind, beside where its item was.
        onScroll={() => trail().length > panel.level && setTrail(trail().slice(0, panel.level))}
      >
        <For each={panel.items}>
          {(entry, i) => (
            <Switch>
              <Match when={entry.kind === "separator"}>
                <div class="context-separator" role="separator" />
              </Match>
              <Match when={entry.kind === "caption" && entry}>{(c) => <div class="context-caption">{c().label}</div>}</Match>
              <Match when={entry.kind === "reactions" && entry}>
                {(r) => (
                  <div class="context-reactions">
                    <For each={r().keys}>
                      {(key) => (
                        <button
                          class="reaction-choice"
                          classList={{ chosen: r().chosen.includes(key) }}
                          aria-label={`React with ${key}`}
                          onClick={() => {
                            closeContextMenu();
                            r().onSelect(key);
                          }}
                        >
                          {key}
                        </button>
                      )}
                    </For>
                    <Show when={r().onMore}>
                      <button
                        class="reaction-choice more"
                        aria-label="More reactions"
                        onClick={() => {
                          closeContextMenu();
                          r().onMore!();
                        }}
                      >
                        <Icon name="plus" size={18} />
                      </button>
                    </Show>
                  </div>
                )}
              </Match>
              <Match when={entry.kind === "item" && entry}>
                {(item) => (
                  <button
                    role={item().checked === undefined ? "menuitem" : "menuitemcheckbox"}
                    aria-checked={item().checked}
                    data-index={i()}
                    class="context-item"
                    classList={{ danger: item().danger }}
                    onMouseEnter={(e) => hover(panel.level, i(), false, e)}
                    onClick={() => {
                      closeContextMenu();
                      item().onSelect();
                    }}
                  >
                    <Show when={hasIcons()}>
                      <span class="context-icon" aria-hidden="true">
                        <Show when={item().icon}>{(icon) => <Icon name={icon()} size={16} />}</Show>
                      </span>
                    </Show>
                    <span class="context-label">{item().label}</span>
                    <Show when={item().hint}>{(hint) => <span class="context-hint">{hint()}</span>}</Show>
                    <Show when={item().checked !== undefined}>
                      <span class="context-switch" classList={{ on: !!item().checked }} aria-hidden="true" />
                    </Show>
                  </button>
                )}
              </Match>
              <Match when={entry.kind === "submenu" && entry}>
                {(sub) => (
                  <button
                    role="menuitem"
                    aria-haspopup="menu"
                    aria-expanded={trail()[panel.level] === i()}
                    data-index={i()}
                    data-submenu="true"
                    class="context-item"
                    classList={{ open: trail()[panel.level] === i() }}
                    onMouseEnter={(e) => hover(panel.level, i(), true, e)}
                    onMouseLeave={(e) => {
                      if (trail()[panel.level] === i()) leftAt = { x: e.clientX, y: e.clientY };
                    }}
                    onClick={() => openSub(panel.level, i(), false)}
                  >
                    <Show when={hasIcons()}>
                      <span class="context-icon" aria-hidden="true">
                        <Show when={sub().icon}>{(icon) => <Icon name={icon()} size={16} />}</Show>
                      </span>
                    </Show>
                    <span class="context-label">{sub().label}</span>
                    <Show when={sub().hint}>{(hint) => <span class="context-hint">{hint()}</span>}</Show>
                    <span class="context-arrow" aria-hidden="true">
                      <Icon name="chevronRight" size={16} />
                    </span>
                  </button>
                )}
              </Match>
            </Switch>
          )}
        </For>
      </div>
    );
  }

  return (
    <div
      class="menu-backdrop"
      onMouseDown={(e) => e.target === e.currentTarget && closeContextMenu()}
      onContextMenu={(e) => {
        e.preventDefault();
        closeContextMenu();
      }}
      // Over the menu itself the wheel scrolls it (a tall one in a small window).
      onWheel={(e) => e.target === e.currentTarget && closeContextMenu()}
    >
      <For each={levels()}>{(items, level) => <Panel items={items} level={level()} />}</For>
    </div>
  );
}
