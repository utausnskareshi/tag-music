import { Component, type ErrorInfo, type ReactNode } from "react";

interface Props {
  children: ReactNode;
}

interface State {
  error: Error | null;
}

/**
 * 描画中の例外を捕捉し、白画面（クラッシュ）の代わりにフォールバック UI を表示する。
 * React のエラーバウンダリはクラスコンポーネントでのみ実装できる。
 */
export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("UI で予期しないエラーが発生しました:", error, info);
  }

  private handleReload = () => {
    this.setState({ error: null });
    window.location.reload();
  };

  render() {
    if (this.state.error) {
      return (
        <div className="flex h-screen w-screen flex-col items-center justify-center gap-4 bg-background p-8 text-center text-foreground">
          <p className="text-lg font-semibold">予期しないエラーが発生しました</p>
          <p className="max-w-md break-words text-sm text-muted-foreground">
            {this.state.error.message || String(this.state.error)}
          </p>
          <button
            type="button"
            onClick={this.handleReload}
            className="rounded-md border px-4 py-2 text-sm font-medium hover:bg-muted"
          >
            再読み込み
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
