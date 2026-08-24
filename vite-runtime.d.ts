declare module "node:fs" {
  export function realpathSync(path: string): string;
}
