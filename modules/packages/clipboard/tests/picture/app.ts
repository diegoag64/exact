import { writePng } from "@exact/clipboard";

export const grants = `clipboard.write`;

// A red pixel and a green one, with a text chunk that must not reach the pasteboard.
const picture = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAAFHRFWHRDb21tZW50AHByaXZhdGUgbm90ZZRKUAkAAAAPSURBVHicY/jPwMDwnwEAB/8B/wF/iacAAAAASUVORK5CYII=";

// The chunk lengths and CRCs are valid, but PNG has no color type 1.
const unreadable = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAEAAABp9UczAAAAD0lEQVR4nGP4z8DA8J8BAAf/Af8Bf4mnAAAAAElFTkSuQmCC";

export async function copyPicture(sample: string): Promise<string> {
  const data = sample === "unreadable" ? unreadable : picture;
  const png = Uint8Array.from(atob(data), (byte) => byte.charCodeAt(0));
  if (sample === "invalid") png[0] = 0;
  try {
    await writePng({ png });
    return "Copied";
  } catch (error) {
    return (error as { code?: string }).code ?? "Unknown error";
  }
}
