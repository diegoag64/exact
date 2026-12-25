declare module "exact:http" {
  export interface RequestOptions {
    method?: string;
    /** A header the transport sets itself, such as `host` or `content-length`, is refused. */
    headers?: Record<string, string>;
    body?: string | ArrayBuffer | ArrayBufferView;
    /**
     * An app file to send instead of `body`, or the bytes of it from `start` (0) up to `end`
     * (the end of the file). iOS and macOS read it while they send it. `grants` needs an
     * `fs.read` line that covers the path. A range past the end of the file sends nothing.
     */
    exactBodyFrom?: string | { path: string; start?: number; end?: number };
  }
  export interface Response {
    readonly status: number;
    /** Lowercase names map to the values reported by the transport, joined with `, `. */
    readonly headers: Readonly<Record<string, string | undefined>>;
    /** The whole body, held in the call's heap. */
    readonly body: ArrayBuffer;
  }
}
