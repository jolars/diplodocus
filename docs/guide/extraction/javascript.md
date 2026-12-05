# JavaScript and TypeScript extraction

Use `ecosystem: javascript` and `extractor: javascript` for an npm package.
Point `metadata-path` at its `package.json` and configure one target per entry
point you want to document. Diplodocus reads source and declaration files
directly. Extraction needs neither Node.js nor an npm install.

For example, this configuration documents the main, SVG, and trajectory
entry points of Eunoia from a sibling checkout:

```yaml
project:
  name: Eunoia
repositories:
  - id: eunoia
    path: ../eunoia
packages:
  - id: eunoia-js
    slug: javascript
    name: Eunoia for JavaScript
    ecosystem: javascript
    repository: eunoia
    path: ts
    metadata-path: package.json
    targets:
      - {id: main, extractor: javascript, path: index.ts, role: public-api}
      - {id: svg, extractor: javascript, path: svg.ts, role: public-api}
      - {id: trajectory, extractor: javascript, path: trajectory.ts, role: public-api}
```

Run `diplodocus build` to generate the reference. Each export is listed under
its target ID, for example `main.euler` or `svg.toSvg`. For packages with
generated entry points, you can select the generated declaration files after
building the package and point `path` at the directory that holds them.

Diplodocus supports ECMAScript module exports in JavaScript and TypeScript,
including named exports, local aliases, and named or star re-exports within
the package. TypeScript references such as `./index.js` can resolve to
`index.ts`. The reference identifies type-only exports at each entry point.
Namespace re-exports such as `export * as tools` and destructured export
declarations produce warnings and are omitted. Select the public entry points
explicitly. The extractor reads package identity from `package.json` and leaves
selection of package export conditions to you.

Write JSDoc comments immediately before the declarations they describe.
Markdown prose, parameter and return notes, examples, and comments on
interface and class members appear in the reference. Inline `{@link name}`
tags can link to exports from the same entry point. Examples are displayed as code. Use `@internal` to exclude an exported declaration from the reference.

Signatures reflect the declarations in the selected files. For inferred
TypeScript types, select compiler-emitted `.d.ts` files if you want to display
the compiler's annotations. CommonJS assignments and re-exports from external
packages are outside the supported surface.
