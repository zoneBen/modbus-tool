/** Clone plain JSON-like data, including Vue reactive proxies. */
export function clonePlain<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}
