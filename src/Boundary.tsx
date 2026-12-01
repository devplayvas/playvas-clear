import { Component } from "react";
import type { ReactNode } from "react";
import { backend } from "./api";
import { Titlebar } from "./Titlebar";
import { t } from "./i18n";

/** Writes an error down; it stays on this computer. */
export function report(error: unknown, where = "") {
  const text = error instanceof Error ? (error.stack ?? String(error)) : String(error);
  void backend.then((api) => api.errorReport(`${where}${where ? ": " : ""}${text}`)).catch(() => {});
}

/** Errors that no screen deals with are written down. */
export function reportUnhandled() {
  window.addEventListener("error", (event) => report(event.error ?? event.message));
  window.addEventListener("unhandledrejection", (event) => report(event.reason, "unhandled"));
}

interface Props {
  name: string;
  /** It holds the whole window. */
  whole?: boolean;
  /** Shows nothing in place of what failed. */
  silent?: boolean;
  children: ReactNode;
}

/** Keeps an error inside the screen it happened in; the others go on. */
export class Boundary extends Component<Props, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: unknown) {
    report(error, this.props.name);
  }

  render() {
    if (!this.state.failed) return this.props.children;
    if (this.props.silent) return null;
    const notice = (
      <div className="cont">
        <div className="card empty broken">
          <b>{t("screenError")}</b>
          <button className="btn pri" onClick={() => this.setState({ failed: false })}>
            {t("openAgain")}
          </button>
        </div>
      </div>
    );
    // Without the window's own buttons it could be neither moved nor closed.
    return this.props.whole ? (
      <div className="win">
        <Boundary name="titlebar" silent>
          <Titlebar />
        </Boundary>
        {notice}
      </div>
    ) : (
      notice
    );
  }
}
