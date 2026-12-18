// @wb-kit name=wb-error-boundary title="Error boundary" deps= ui=button kit=wb-log,wb-load-state
// A render error anywhere below this boundary shows a recoverable panel instead of unmounting the whole app to a
// blank screen. React has no hook for this, so it is the one class component in the kit. Wrap the app once at the
// root (main.tsx: <ErrorBoundary><App /></ErrorBoundary>) and, if a page can fail on its own, once around that page
// with `resetKeys` so navigating away clears it. The error is logged (wb-log `app.crash`) and passed to `onError`.
import { Component, type ErrorInfo, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { logAction } from "./log";
import { ErrorState } from "./load-state";

type Props = {
  children: ReactNode;
  /** What failed, for the log line and the heading ("app", "settings page"). */
  name?: string;
  /** Replaces the default panel; gets the error and a reset that renders the children again. */
  fallback?: (error: Error, reset: () => void) => ReactNode;
  /** Report the error (telemetry); the boundary has already logged it. */
  onError?: (error: Error, info: ErrorInfo) => void;
  /** When any of these change (a route, an id) a shown error is cleared. */
  resetKeys?: unknown[];
};

type State = { error: Error | null };

function same(a: unknown[] = [], b: unknown[] = []) {
  return a.length === b.length && a.every((x, i) => Object.is(x, b[i]));
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: unknown): State {
    return { error: error instanceof Error ? error : new Error(String(error)) };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    logAction(`${this.props.name ?? "app"}.crash`, { message: error.message, stack: info.componentStack ?? "" });
    this.props.onError?.(error, info);
  }

  componentDidUpdate(prev: Props) {
    if (this.state.error && !same(prev.resetKeys, this.props.resetKeys)) this.reset();
  }

  reset = () => this.setState({ error: null });

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    if (this.props.fallback) return this.props.fallback(error, this.reset);
    const name = this.props.name ?? "app";
    return (
      <div data-wb-crash className="grid min-h-[50vh] place-items-center p-6">
        <ErrorState
          name={name}
          title="Something went wrong"
          body={<>This part of the {name} stopped working. Your work elsewhere is safe. <span className="font-mono text-xs">{error.message}</span></>}
          onRetry={this.reset}
          action={
            <Button variant="ghost" className="wb-press h-9 rounded-full" onClick={() => { logAction(`${name}.reload`); location.reload(); }}>
              Reload the page
            </Button>
          }
        />
      </div>
    );
  }
}
