import * as React from "react";
import { AlertTriangle, RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";

interface State {
  hasError: boolean;
  message: string;
}

export class ErrorBoundary extends React.Component<{ children: React.ReactNode }, State> {
  state: State = { hasError: false, message: "" };

  static getDerivedStateFromError(err: Error): State {
    return { hasError: true, message: err?.message || "Unexpected rendering error" };
  }

  render() {
    if (this.state.hasError) {
      return (
        <div className="flex h-full w-full items-center justify-center bg-background p-6">
          <div className="max-w-md rounded-xl border border-destructive/40 bg-card p-6 text-center shadow-xl">
            <AlertTriangle className="mx-auto mb-3 h-8 w-8 text-destructive" />
            <h2 className="text-sm font-semibold text-foreground">Workspace Recovery</h2>
            <p className="mt-1.5 font-mono text-xs text-muted-foreground">{this.state.message}</p>
            <Button
              className="mt-4"
              onClick={() => this.setState({ hasError: false, message: "" })}
            >
              <RotateCcw className="h-3.5 w-3.5" />
              Reload View
            </Button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
