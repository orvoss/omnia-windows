import { render } from "solid-js/web";
import { App } from "./App";
import { installPlainPaste } from "./lib/plainPaste";
import { loadStreamBase } from "./lib/media";
import "./theme/emoji-font.css";
// The text font (the phone's is Google Sans Text, which can't be bundled): Inter, SIL OFL 1.1 (theme/fonts/Inter-OFL.txt).
import "@fontsource-variable/inter/wght.css";
import "./theme/tokens.css";
import "./theme/base.css";
import "./theme/vscode.css";

installPlainPaste();
// Videos need the Linux video server's address before anything shows one.
void loadStreamBase().finally(() => render(() => <App />, document.getElementById("root")!));
