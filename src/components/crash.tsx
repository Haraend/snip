import { Component, type ReactNode } from "react";

/** Shows a render error instead of leaving a dead window. Plain markup: the UI kit may be what failed. */
export class CrashScreen extends Component<{ children: ReactNode }, { error: string | null }> {
  state = { error: null as string | null };

  static getDerivedStateFromError(e: unknown) {
    const err = e instanceof Error ? e : new Error(String(e));
    return { error: `${err.name}: ${err.message}\n${err.stack ?? ""}` };
  }

  render() {
    const { error } = this.state;
    if (error === null) return this.props.children;
    return (
      <div className="flex h-full flex-col gap-3 bg-app p-4 text-fg">
        <div className="text-sm font-semibold">Snip hit an error</div>
        <pre className="min-h-0 flex-1 overflow-auto rounded-md border border-line bg-panel p-3 font-mono text-xs whitespace-pre-wrap" data-selectable>
          {error}
        </pre>
        <div className="flex gap-2">
          <button type="button" className="h-7 rounded-md border border-line-strong bg-raised px-3 text-sm" onClick={() => void navigator.clipboard.writeText(error)}>
            Copy
          </button>
          <button type="button" className="h-7 rounded-md bg-accent px-3 text-sm text-accent-fg" onClick={() => window.location.reload()}>
            Reload
          </button>
        </div>
      </div>
    );
  }
}
