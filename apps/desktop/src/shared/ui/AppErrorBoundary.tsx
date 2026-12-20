import { Component } from "react";
import type { ErrorInfo, ReactNode } from "react";
import { FolderOpen, RotateCcw, TriangleAlert } from "lucide-react";

import { openLogDirectory, reportFrontendError } from "../diagnostics";
import i18n from "i18next";

interface State {
  failed: boolean;
  reportId: string | null;
}

export function FatalErrorScreen({ reportId }: { reportId: string | null }) {
  return (
    <main className="fatal-error-screen" role="alert">
      <section className="fatal-error-card">
        <div className="fatal-error-icon" aria-hidden="true"><TriangleAlert size={24} /></div>
        <div className="fatal-error-copy">
          <h1>{i18n.t("diagnostics.fatalTitle", { defaultValue: "VRCS encountered an unexpected error" })}</h1>
          <p>{i18n.t("diagnostics.fatalDescription", { defaultValue: "The error was saved locally. Reload the interface or open the log folder for details." })}</p>
          {reportId && (
            <small>{i18n.t("diagnostics.reportId", { id: reportId, defaultValue: `Report ID: ${reportId}` })}</small>
          )}
        </div>
        <div className="fatal-error-actions">
          <button
            className="secondary-button"
            type="button"
            onClick={() => void openLogDirectory().catch((reason) => {
              console.warn("Failed to open log directory", reason);
            })}
          >
            <FolderOpen size={16} />
            {i18n.t("diagnostics.openLogs", { defaultValue: "Open logs" })}
          </button>
          <button className="primary-button" type="button" onClick={() => window.location.reload()}>
            <RotateCcw size={16} />
            {i18n.t("diagnostics.reload", { defaultValue: "Reload" })}
          </button>
        </div>
      </section>
    </main>
  );
}

export class AppErrorBoundary extends Component<{ children: ReactNode }, State> {
  state: State = { failed: false, reportId: null };

  static getDerivedStateFromError(): State {
    return { failed: true, reportId: null };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    void reportFrontendError({
      kind: "render",
      operation: "react_render",
      message: error.message || error.name,
      stack: error.stack,
      componentStack: info.componentStack ?? undefined,
    }).then((reportId) => {
      if (reportId) this.setState({ reportId });
    });
  }

  render() {
    if (!this.state.failed) return this.props.children;

    return <FatalErrorScreen reportId={this.state.reportId} />;
  }
}

export class SectionErrorBoundary extends Component<
  { section: string; resetKey?: string; fallback?: ReactNode; children: ReactNode },
  State
> {
  state: State = { failed: false, reportId: null };

  static getDerivedStateFromError(): State {
    return { failed: true, reportId: null };
  }

  componentDidUpdate(prevProps: { section: string; resetKey?: string }): void {
    if (this.state.failed && prevProps.resetKey !== this.props.resetKey) {
      this.setState({ failed: false, reportId: null });
    }
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    void reportFrontendError({
      kind: "render",
      operation: `react_render_${this.props.section}`,
      message: error.message || error.name,
      stack: error.stack,
      componentStack: info.componentStack ?? undefined,
    }).then((reportId) => {
      if (reportId) this.setState({ reportId });
    });
  }

  render() {
    if (!this.state.failed) return this.props.children;
    if (this.props.fallback !== undefined) return this.props.fallback;

    return (
      <div className="fatal-error-screen section-error-screen" role="alert">
        <section className="fatal-error-card">
          <div className="fatal-error-icon" aria-hidden="true"><TriangleAlert size={24} /></div>
          <div className="fatal-error-copy">
            <h1>{i18n.t("diagnostics.fatalTitle", { defaultValue: "VRCS encountered an unexpected error" })}</h1>
            <p>{i18n.t("diagnostics.fatalDescription", { defaultValue: "The error was saved locally. Reload the interface or open the log folder for details." })}</p>
            {this.state.reportId && (
              <small>{i18n.t("diagnostics.reportId", { id: this.state.reportId, defaultValue: `Report ID: ${this.state.reportId}` })}</small>
            )}
          </div>
          <div className="fatal-error-actions">
            <button
              className="primary-button"
              type="button"
              onClick={() => this.setState({ failed: false, reportId: null })}
            >
              <RotateCcw size={16} />
              {i18n.t("common.retry", { defaultValue: "Retry" })}
            </button>
          </div>
        </section>
      </div>
    );
  }
}
