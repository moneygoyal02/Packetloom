/**
 * What this package uses of Node's own modules, declared here as the browser's APIs are
 * declared in `browser/real.ts`, since the types package of Node is no dependency of this
 * project (docs/roadmap.md, D126): what the build reads of the package's own files
 * (`vite.config.ts`), and what the test of the script of the package runs it with
 * (`findMediaScript.test.ts`).
 */
declare module "node:fs" {
  export function readFileSync(path: string | URL, encoding: "utf8"): string;
}

declare module "node:vm" {
  export function createContext(context: object): object;
  export class Script {
    constructor(code: string, options?: { readonly filename?: string });
    runInNewContext(context: object): unknown;
    runInContext(context: object): unknown;
  }
}
