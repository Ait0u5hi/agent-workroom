// Catches an unexpected React error so the page shows what went wrong and a Reload button instead of going blank.
import { Component, type ErrorInfo, type ReactNode } from "react";

type State = { error: Error | null };

export class ErrorBoundary extends Component<{ children: ReactNode }, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("Workroom page error:", error, info.componentStack);
  }

  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="flex min-h-screen items-center justify-center bg-background p-6 text-foreground">
        <div className="max-w-md rounded-xl border border-border bg-card p-6 shadow-sm">
          <h1 className="text-lg font-semibold">Something went wrong on this page</h1>
          <p className="mt-2 text-sm text-muted-foreground">
            {this.state.error.message || "An unexpected error stopped the page from drawing."}
          </p>
          <div className="mt-4 flex gap-2">
            <button type="button" className="rounded-md bg-primary px-3 py-1.5 text-sm font-medium text-primary-foreground"
              onClick={() => location.reload()}>Reload page</button>
            <button type="button" className="rounded-md border border-border px-3 py-1.5 text-sm font-medium"
              onClick={() => this.setState({ error: null })}>Try again</button>
          </div>
        </div>
      </div>
    );
  }
}
