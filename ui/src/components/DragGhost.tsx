import { Show } from "solid-js";
import { dragging } from "../lib/chatDrag";

/** The label that follows the pointer while chats are dragged (CSS in RoomList.css). */
export function DragGhost() {
  return (
    <Show when={dragging()}>
      {(drag) => (
        <div class="drag-ghost" style={{ left: `${drag().x}px`, top: `${drag().y}px` }}>
          {drag().label}
        </div>
      )}
    </Show>
  );
}
