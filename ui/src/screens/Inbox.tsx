import { nsfwMode, toggleNsfw } from "../lib/nsfw";
import { For, Show, createEffect, createMemo, createResource, createSignal, onCleanup, onMount } from "solid-js";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { core } from "../lib/core";
import { openMatrixLink } from "../lib/links";
import { listedChats } from "../lib/folderOpen";
import { DragGhost } from "../components/DragGhost";
import { windowTitle } from "../lib/format";
import { closeRoom, openRoom as openChat, selectView, session, signedOut } from "../lib/session";
import { escapeTarget, openContextMenu, overlayOpen, showError } from "../lib/overlays";
import { Icon } from "../components/Icon";
import { ListFilters } from "../components/ListFilters";
import { SelectionBar } from "../components/SelectionBar";
import { isSelecting, stopSelecting } from "../lib/chatSelection";
import { Notices, type Notice } from "../components/Notices";
import { statusNotices } from "../components/Status";
import { filtersShown, toggleFiltersShown } from "../lib/filtersShown";
import { PeopleFilter } from "../components/PeopleFilter";
import { Overlays } from "../components/Overlays";
import { PinnedChats } from "../components/PinnedChats";
import { StoriesRow } from "../components/StoriesRow";
import { Rail, viewTitle } from "../components/Rail";
import { RoomList } from "../components/RoomList";
import { ListResizer, useShownListWidth } from "../components/ListResizer";
import { SidePane } from "../components/SidePane";
import { Timeline } from "../components/Timeline";
import { Recovery } from "../components/Recovery";
import { NetworkLogin } from "../components/NetworkLogin";
import { Search } from "../components/Search";
import { openSearch, search } from "../lib/search";
import { pane } from "../lib/panes";
import { itemAt, menuViewIndex, railViewKey } from "../lib/chatShortcuts";
import { railVisibleViews } from "../lib/railViews";
import { SettingsHost } from "../components/Settings";
import { openSettings } from "../lib/settingsNav";
import { NewChat } from "../components/NewChat";
import { MatrixSpaces } from "../components/MatrixSpaces";
import { MergeReview } from "../components/MergeReview";
import { DeviceVerification } from "../components/DeviceVerification";
import { openBugReport } from "../lib/bugReport";
import { checkForUpdate, dismissUpdate, installUpdate, offeredUpdate, startUpdateChecks, updateState } from "../lib/updates";
import { formatShortcut, isMac } from "../lib/platform";
import "./Inbox.css";

export function Inbox() {
  const [recovering, setRecovering] = createSignal(false);
  const [newChat, setNewChat] = createSignal(false);
  const [spacesOpen, setSpacesOpen] = createSignal(false);
  const [mergeReview, setMergeReview] = createSignal(false);
  const listedRoom = createMemo(() => listedChats(session.pinned, session.rooms).find((r) => r.roomId === session.openRoomId()) ?? null);
  // A chat that isn't in the list being shown (a discussion group tucked under its channel, or one opened from search
  // in another view) still gets its header: its row from the whole list.
  const [unlistedRoom] = createResource(
    () => (!listedRoom() && session.openRoomId()) || null,
    async (id) => (await core.everyChat().catch(() => [])).find((r) => r.roomId === id) ?? null,
  );
  const openRoom = createMemo(() => {
    const listed = listedRoom();
    if (listed) return listed;
    const found = unlistedRoom.latest;
    return found && found.roomId === session.openRoomId() ? found : null;
  });
  const title = () => viewTitle(session.selection().view, session.selection().network);
  const offline = () => session.roomsLoaded() && session.sync() !== "running" && session.sync() !== "idle";
  /** macOS: the window's title bar is part of the page, and these empty areas move the window. */
  const dragRegion = isMac() ? "" : undefined;

  const covered = () => overlayOpen({ viewer: !!session.viewing(), search: search.open() });

  /** Opens the rail's `index`th view (from 0), if the rail has that many. */
  function goToView(index: number) {
    const view = itemAt(railVisibleViews(), index);
    if (view) selectView(view);
  }

  // Esc ends selecting chats (under an overlay it's the overlay's, and with the side pane open it's the next layer).
  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      if (escapeTarget({ overlay: covered(), selecting: isSelecting(), pane: !!pane() }) !== "selection") return;
      e.preventDefault();
      stopSelecting();
    };
    // Ctrl/Cmd+1 to 9 open the rail's views (macOS's Go menu sends them as `go-view-N` actions instead).
    const onViewKey = (e: KeyboardEvent) => {
      const index = railViewKey(e);
      if (index === null || covered()) return;
      e.preventDefault();
      goToView(index);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keydown", onViewKey);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keydown", onViewKey);
    });
  });

  // A toast was clicked: the shell has brought the window back; open its chat.
  onMount(() => {
    startUpdateChecks();
    if (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1") return;
    const unlisten = listen<string>("open-chat", (e) => {
      core.takePendingChat().catch(() => {});
      openChat(e.payload).catch(showError);
    });
    // A matrix: link from another app (To-Do's link back to a message).
    const unlistenLinks = listen<string>("open-link", (e) => {
      core.takePendingLink().catch(() => {});
      void openMatrixLink(e.payload);
    });
    // macOS's menu bar (the app's menus; zooming is handled in App.tsx).
    const unlistenMenu = listen<string>("menu-action", (e) => {
      switch (e.payload) {
        case "settings":
          openSettings();
          break;
        case "check-updates":
          openSettings("about");
          void checkForUpdate();
          break;
        case "new-chat":
          setNewChat(true);
          break;
        case "search-chats":
          openSearch("chats");
          break;
        case "search-messages":
          openSearch("messages", null);
          break;
        default: {
          // The Go menu's Rail View 1 to 9 (its chat actions are the chat list's).
          const index = menuViewIndex(e.payload);
          if (index !== null && !covered()) goToView(index);
        }
      }
    });
    onCleanup(() => {
      unlisten.then((stop) => stop());
      unlistenLinks.then((stop) => stop());
      unlistenMenu.then((stop) => stop());
    });
    // A toast or a link that started omnia came before this listened.
    core.takePendingChat().then((room) => (room ? openChat(room) : undefined)).catch(showError);
    core.takePendingLink().then((link) => (link ? openMatrixLink(link) : undefined)).catch(showError);
  });

  // The unread total in the window's title too (the shell puts it on the tray icon and the taskbar button).
  createEffect(() => {
    const title = windowTitle(session.unreadTotal());
    document.title = title;
    if (!(import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1")) getCurrentWindow().setTitle(title).catch(() => {});
  });
  onCleanup(() => (document.title = "omnia"));

  /** The chat list's ⋮ menu. */
  function openMenu(e: MouseEvent) {
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const userId = session.userId();
    openContextMenu({
      x: rect.right,
      y: rect.bottom + 6,
      align: "right",
      items: [
        ...(userId ? [{ kind: "caption", label: userId } as const, { kind: "separator" } as const] : []),
        { kind: "item", label: "Settings", icon: "settings", hint: formatShortcut("Ctrl+,"), onSelect: () => openSettings() },
        { kind: "item", label: "NSFW mode", icon: "imageOff", checked: nsfwMode(), onSelect: toggleNsfw },
        { kind: "separator" },
        { kind: "item", label: "Hidden chats", icon: "hidden", onSelect: () => selectView("hidden") },
        { kind: "item", label: "Matrix spaces", icon: "spaces", onSelect: () => setSpacesOpen(true) },
        { kind: "item", label: "Find chats to merge", icon: "merge", onSelect: () => setMergeReview(true) },
        { kind: "item", label: "Report a problem", icon: "flag", onSelect: () => openBugReport() },
        { kind: "separator" },
        { kind: "item", label: "Sign out", icon: "logOut", danger: true, onSelect: () => void signOut() },
      ],
    });
  }

  async function signOut() {
    try {
      await core.logout();
    } finally {
      signedOut();
    }
  }

  /** The chat list's notices, the most pressing first: only the first shows until they're opened. */
  const notices = createMemo((): Notice[] => {
    const list: Notice[] = [];
    if (offline()) list.push({ key: "offline", text: "Offline. omnia will reconnect by itself.", tone: "warning", icon: "accounts" });
    list.push(...statusNotices());
    const update = offeredUpdate();
    if (updateState().kind === "installing") {
      list.push({ key: "update", text: "Downloading the update… omnia restarts when it's in.", tone: "info", icon: "download" });
    } else if (update) {
      list.push({
        key: "update",
        text: `omnia ${update.version} is out.`,
        tone: "info",
        icon: "download",
        action: updateState().kind === "available" ? { label: "Update", onSelect: () => void installUpdate() } : undefined,
        onDismiss: updateState().kind === "available" ? dismissUpdate : undefined,
      });
    }
    if (session.verification() === "unverified") {
      list.push({
        key: "verify",
        text: "Verify this computer (recovery key or another device) to read your encrypted messages.",
        tone: "info",
        icon: "shield",
        action: { label: "Verify", onSelect: () => setRecovering(true) },
      });
    }
    return list;
  });

  const listWidth = useShownListWidth();

  return (
    <div class="inbox" classList={{ "chat-open": session.openRoomId() !== null }} style={{ "--rail": `${listWidth()}px` }}>
      <div class="inbox-nav">
        <Rail />
        <aside class="inbox-list">
          <Show when={isSelecting()}>
            <SelectionBar />
          </Show>
          <header class="inbox-header" hidden={isSelecting()} data-tauri-drag-region={dragRegion}>
            {/* Hidden isn't on the rail by default: the menu, Ctrl+K ("hidden") and double-clicking the title (the phone's long press) open it. */}
            <h1
              class="inbox-title"
              title="Double-click for hidden chats"
              onDblClick={() => selectView("hidden")}
            >
              {title()}
            </h1>
            <button class="icon-button" aria-label="New chat" title="New chat" onClick={() => setNewChat(true)}>
              <Icon name="edit" size={20} />
            </button>
            <button
              class="icon-button"
              classList={{ pressed: filtersShown() }}
              aria-label="Filters"
              aria-pressed={filtersShown()}
              title={filtersShown() ? "Hide filters" : "Filter chats"}
              onClick={toggleFiltersShown}
            >
              <Icon name="filter" size={20} />
            </button>
            <button class="icon-button" aria-label="Search" title={`Search (${formatShortcut("Ctrl+K")})`} onClick={() => openSearch("chats")}>
              <Icon name="search" size={20} />
            </button>
            <button class="icon-button" aria-label="Menu" title="Menu" onClick={openMenu}>
              <Icon name="more" size={20} />
            </button>
          </header>
          <Notices notices={notices()} />
          <Show when={filtersShown()}>
            <ListFilters />
          </Show>
          <StoriesRow />
          <PinnedChats />
          <Show when={session.selection().view === "people"}>
            <PeopleFilter />
          </Show>
          <RoomList />
        </aside>
        <ListResizer />
      </div>
      <section class="inbox-chat" data-tauri-drag-region={session.openRoomId() ? undefined : dragRegion}>
        <Show when={session.openRoomId()} fallback={<NoChat />}>
          <div class="chat-with-pane">
            <Timeline room={openRoom()} onBack={closeRoom} />
            <SidePane room={openRoom()} />
          </div>
        </Show>
      </section>
      <Overlays />
      <SettingsHost />
      <DragGhost />
      <Show when={session.deviceVerification()} keyed>
        {(state) => <DeviceVerification state={state} />}
      </Show>
      <Show when={spacesOpen()}>
        <MatrixSpaces onClose={() => setSpacesOpen(false)} />
      </Show>
      <Show when={mergeReview()}>
        <MergeReview onClose={() => setMergeReview(false)} />
      </Show>
      <Show when={newChat()}>
        <NewChat onClose={() => setNewChat(false)} />
      </Show>
      <Show when={recovering()}>
        <Recovery onClose={() => setRecovering(false)} />
      </Show>
      <NetworkLogin />
      <Search />
    </div>
  );
}

/** The chat side while no chat is open: what to do, and the keys that get there fastest. */
function NoChat() {
  const keys: [string, string][] = [
    [formatShortcut("Ctrl+K"), "Go to a chat"],
    [formatShortcut("Ctrl+Shift+F"), "Search all messages"],
    [formatShortcut("Ctrl+,"), "Settings"],
  ];
  return (
    <div class="no-chat">
      <p>Pick a chat</p>
      <dl class="no-chat-keys">
        <For each={keys}>
          {([key, what]) => (
            <>
              <dt>
                <kbd>{key}</kbd>
              </dt>
              <dd>{what}</dd>
            </>
          )}
        </For>
      </dl>
    </div>
  );
}
