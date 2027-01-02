# Changelog

## [0.24.1](https://github.com/jolars/diplodocus/compare/v0.24.0...v0.24.1) (2027-01-02)

### Bug Fixes

- **deps:** update cargo dependencies (#94) ([`5990b6b`](https://github.com/jolars/diplodocus/commit/5990b6b9c8382ba10c22745a59a0a831b4d4b1b5))

## [0.24.0](https://github.com/jolars/diplodocus/compare/v0.23.1...v0.24.0) (2026-12-29)

### Features

- derive guide breadcrumbs and adjacent page links from the sidebar ([`ccce503`](https://github.com/jolars/diplodocus/commit/ccce503a4e147e424ca4f65581c24859b1e76aaf))
- customize Quarto cross-reference prefixes and numbering ([`03b43aa`](https://github.com/jolars/diplodocus/commit/03b43aa800b94034e9a39250b61cbe3e7798bfa7))
- support Quarto caption placement and computed captions ([`6329d82`](https://github.com/jolars/diplodocus/commit/6329d82877793955a8226c7175a04368b0531c15))
- support Quarto theorems, proofs, and statement references ([`d4a17f4`](https://github.com/jolars/diplodocus/commit/d4a17f43003434bd218a793411a9c72bc3eb01d4))
- support `tbl-subcap` and generated QMD subtable references ([`bd9b233`](https://github.com/jolars/diplodocus/commit/bd9b233a05a4f026fd457829473997306ebd0288))
- support independently labeled Quarto subtables ([`6ac390e`](https://github.com/jolars/diplodocus/commit/6ac390e885504f3e885de46dddcedeb5f2332661))
- support generated QMD subfigure references and automatic captions ([`6274876`](https://github.com/jolars/diplodocus/commit/62748765197e705133ac8045f0afa86623009226))
- support captions and cross-references for executable QMD listings ([`bae99c0`](https://github.com/jolars/diplodocus/commit/bae99c06fd9a7c64a4f809b7dcf0c0d85bf548ea))
- support document-relative paths in QMD includes ([`dd19b97`](https://github.com/jolars/diplodocus/commit/dd19b97336c144042451dea182e0b4a9281ce7cb))
- support conditional QMD spans and static code fences ([`6c6e35d`](https://github.com/jolars/diplodocus/commit/6c6e35da5175c2eb24adb5d098274fad981a1f6f))
- wrap QMD code and toggle source visibility across a guide ([`9d5b15c`](https://github.com/jolars/diplodocus/commit/9d5b15cbe0a8ed8c3f560ba9848fa65d7b1f7eb4))
- control QMD warnings and native R messages per page or cell ([`96d3da5`](https://github.com/jolars/diplodocus/commit/96d3da5b836883cda400c06d15d30d7cf8d284c9))
- skip underscore-prefixed QMD partials during page discovery ([`0ebbb0a`](https://github.com/jolars/diplodocus/commit/0ebbb0a1d6469d2b3c80d21fd721823550e669b8))
- render QMD margin notes and inline asides with responsive fallbacks ([`ddd49a4`](https://github.com/jolars/diplodocus/commit/ddd49a45a5332a7e018264f2920fc6fe63203d87))
- arrange QMD blocks in responsive rows and columns ([`d71431a`](https://github.com/jolars/diplodocus/commit/d71431ab016b4f9cc8e7253f9a6318353f0721a6))
- widen individual QMD blocks within the article gutters ([`96f5ff2`](https://github.com/jolars/diplodocus/commit/96f5ff201f39a96cce393489349796bc613c3135))
- support Quarto variables, metadata shortcodes, keyboard shortcuts, and conditional divs ([`60b6172`](https://github.com/jolars/diplodocus/commit/60b617207e9c4a84bddf53ff386fa007f58cd553))
- inherit Quarto metadata from collection and directory defaults ([`f12fe2e`](https://github.com/jolars/diplodocus/commit/f12fe2e5062a0ddbfaadbd149ef870a957bdb5ee))
- automatically refresh missing and stale frozen QMD results ([`3b63cd9`](https://github.com/jolars/diplodocus/commit/3b63cd99a67cf77f26de14482e67418b1d3e0976))
- freeze selected Jupyter and native QMD guides for offline reuse ([`6c2cb51`](https://github.com/jolars/diplodocus/commit/6c2cb516b18ae1b6f3328d85614924a0f4635d73))
- size and arrange Quarto cell outputs and caption generated tables ([`488ba63`](https://github.com/jolars/diplodocus/commit/488ba634ad7f1f2a2e83ebad9585910a27330fba))
- evaluate inline expressions and document parameters in Quarto guides ([`8e0746f`](https://github.com/jolars/diplodocus/commit/8e0746f19dc9d10bd861fa435eb52a55935d28bb))
- embed videos and selected notebook cells in Quarto guides ([`a6d0902`](https://github.com/jolars/diplodocus/commit/a6d09028da7a9c2f8b64c5581d2e48db9ba235ae))
- render Mermaid and Graphviz diagrams in Quarto guides ([`ba96a15`](https://github.com/jolars/diplodocus/commit/ba96a15f3216032fd72578965a629979233c1731))
- connect Quarto code annotations to numbered explanations ([`48a7137`](https://github.com/jolars/diplodocus/commit/48a71373768ed2a53224ae7d3dbad3fb6ed42588))
- fold Quarto cell source independently of its output ([`ce5ebcb`](https://github.com/jolars/diplodocus/commit/ce5ebcb74d7ca71159afc66748556f8cba0e0c48))
- show filenames, line numbers and highlights in Quarto code blocks ([`60716f9`](https://github.com/jolars/diplodocus/commit/60716f9ca59a0c88ef34c961b7a893fa071df008))
- honor Quarto callout titles and presentation options ([`d72870c`](https://github.com/jolars/diplodocus/commit/d72870caadd30770b868baf2fcb4db4f03629ca9))
- separate header navigation from utility controls ([`49821df`](https://github.com/jolars/diplodocus/commit/49821dfa2e577ab58f3a2afb01b349a359014fef))
- simplify the search button to an icon ([`57bce77`](https://github.com/jolars/diplodocus/commit/57bce7794bbed9db692eb7fdbf45a89ca8b368dc))
- support Quarto guide title blocks and navigation ([`1568b77`](https://github.com/jolars/diplodocus/commit/1568b7777b3d1257b2afd22b81599d8015fc2b35))
- extend Quarto citation support ([`75cd5f9`](https://github.com/jolars/diplodocus/commit/75cd5f9f646916c398e6a6ecb1e27b8dc5aebc94))
- support Quarto grid and list tables ([`929dffb`](https://github.com/jolars/diplodocus/commit/929dffb1f7be292405da621877d254a4a20890a7))
- support footnotes in Quarto guides ([`c383289`](https://github.com/jolars/diplodocus/commit/c38328938f655dcbfa549357d2adecd7b1bf47f8))
- support Quarto figure panels and lightboxes ([`d5a1362`](https://github.com/jolars/diplodocus/commit/d5a13629f6bb367bbbdf689b7b738428d3f20b30))
- resolve numbered Quarto guide cross-references ([`439c9aa`](https://github.com/jolars/diplodocus/commit/439c9aa7f4d93bdcaf06ad2add2090edb8d08c56))
- support Pandoc citations in Quarto guides ([`d4f6cf3`](https://github.com/jolars/diplodocus/commit/d4f6cf3f1388aa9936378a12a5ef69bec5fbcca5))

### Bug Fixes

- **deps:** update rust crate charts-rs to v2.9.0 (#91) ([`566c23c`](https://github.com/jolars/diplodocus/commit/566c23c9cbd7f65908e417280479ec438ab99ffa))
- **deps:** update rust crate serde-saphyr to v3.2.0 (#90) ([`68a9948`](https://github.com/jolars/diplodocus/commit/68a99489a437dc1493ad0c9bec7d5306bdb8483d))
- keep wrapped code beside its line number ([`47d77ce`](https://github.com/jolars/diplodocus/commit/47d77ce95dc0eb61629f84c5609734066e9492e5))
- **deps:** update cargo dependencies (#88) ([`d1a4b2e`](https://github.com/jolars/diplodocus/commit/d1a4b2e0ce7f1aae5ce114f1304e38fec2ab9c6d))
- **deps:** update cargo dependencies (#85) ([`10c76cf`](https://github.com/jolars/diplodocus/commit/10c76cfbc27561f09aa7abe796d009548fc48679))
- **deps:** update rust crate notify to v9.0.1 (#84) ([`b61815d`](https://github.com/jolars/diplodocus/commit/b61815d732b39aba7e77897a2dd19332b69c828b))
- **deps:** update rust crate fatou-parser to v1.0.1 (#83) ([`6b194ab`](https://github.com/jolars/diplodocus/commit/6b194ab7c591bd00d1237ba3f3b7d11631948019))
- balance spacing between header controls ([`e039f55`](https://github.com/jolars/diplodocus/commit/e039f553ec53aaf0558e65137a1fa375f3e6b6ff))
- **deps:** update ruff python crates to v0.0.25 (#82) ([`35fb1a1`](https://github.com/jolars/diplodocus/commit/35fb1a1d08722c8f3c9e73b2aa8d2c54199f8737))

## [0.23.1](https://github.com/jolars/diplodocus/compare/v0.23.0...v0.23.1) (2026-12-17)

### Bug Fixes

- ship static CLI in all Linux PyPI wheels ([`baedc89`](https://github.com/jolars/diplodocus/commit/baedc89b2e9fdd6492a71b1d136130e449bcd392))
- **deps:** update rust crate zune-jpeg to v0.5.17 (#79) ([`b2ccfed`](https://github.com/jolars/diplodocus/commit/b2ccfed3540c73726edac62b3d966f3015b1e998))
- **deps:** update Vite to 6.4.6 ([`f4292c4`](https://github.com/jolars/diplodocus/commit/f4292c4d79920089ae4bc6eb92daa7a8edbdc644))

### Performance Improvements

- **serve:** add pages to the live preview generation ([`6dd67d7`](https://github.com/jolars/diplodocus/commit/6dd67d7bc516743b9dbf2dd7003fa6d70aa53f8f))
- **serve:** update package guide pages in place ([`059ce6c`](https://github.com/jolars/diplodocus/commit/059ce6cbd14e0b2f7600202506c4434f6257960a))
- **serve:** reduce watcher work under file churn ([`a90bd34`](https://github.com/jolars/diplodocus/commit/a90bd340ca877abe9362cd8a493da5a3561d911e))
- **serve:** wake package previews on file changes ([`b676a05`](https://github.com/jolars/diplodocus/commit/b676a05eae3f84fa3c81ae4a3cbfcf875e7eed0a))

## [0.23.0](https://github.com/jolars/diplodocus/compare/v0.22.1...v0.23.0) (2026-12-16)

### Features

- build documentation for confirmed package releases ([`5075846`](https://github.com/jolars/diplodocus/commit/5075846afd7b41bc0f9b6b68d1ac7004d5955c11))

### Bug Fixes

- **deps:** update rust crate arity-parser to v1 (#77) ([`c151e37`](https://github.com/jolars/diplodocus/commit/c151e37c9b838110fca7ca9ffc5ea5e4a102b48a))
- **deps:** update rust crate zune-core to v0.5.5 (#78) ([`eb3ce12`](https://github.com/jolars/diplodocus/commit/eb3ce124e99f7580f69260aad303dec8efbb5e3b))
- **deps:** update rust crate panache-parser to v0.38.0 (#57) ([`dd26f84`](https://github.com/jolars/diplodocus/commit/dd26f84c116d2f743f64a22b8cbb37196424c4d1))
- **deps:** update cargo dependencies (#76) ([`f03dd04`](https://github.com/jolars/diplodocus/commit/f03dd049e60c6c2cd6efc658742d0babbf40ad6e))
- **deps:** update rust crate katex to v0.4.1 (#75) ([`8d7d13f`](https://github.com/jolars/diplodocus/commit/8d7d13f611ffa9b309671706806beb1899829d6c))
- **deps:** update cargo dependencies (#74) ([`ad1b3c7`](https://github.com/jolars/diplodocus/commit/ad1b3c71fa36e5b403ded68be9143da4e3c21c73))
- **deps:** update rust crate rusqlite to v0.44.0 (#72) ([`340e2b3`](https://github.com/jolars/diplodocus/commit/340e2b360ab8cfb8a8d8d6e6a9c430b1b6e3e9fb))
- **deps:** update rust crate pyproject-toml to v0.14.0 (#71) ([`d7e2319`](https://github.com/jolars/diplodocus/commit/d7e23198aa9a785e57b866247b6a1439ad163029))
- derive Python parser versions from `Cargo.lock` ([`57ea385`](https://github.com/jolars/diplodocus/commit/57ea385627e87125c6c910859d8015188772cb7e)), refs [#71](https://github.com/jolars/diplodocus/issues/71)
- **deps:** update Ruff Python crates to 0.0.24 ([`bc15b13`](https://github.com/jolars/diplodocus/commit/bc15b13690e42476cbf5adcb97e34b72f8c6758d))

## [0.22.1](https://github.com/jolars/diplodocus/compare/v0.22.0...v0.22.1) (2026-12-10)

### Bug Fixes

- **deps:** upgrade `fatou-parser` to 1.0.0 ([`e9bd0f7`](https://github.com/jolars/diplodocus/commit/e9bd0f7faa8a4697e934039095a25e11eba00b49))
- **deps:** upgrade Tree-sitter runtime and JavaScript grammar ([`8d54734`](https://github.com/jolars/diplodocus/commit/8d54734f98483a61fe442b63d4fe016573e7b1ea)), refs [#60](https://github.com/jolars/diplodocus/issues/60) and [#61](https://github.com/jolars/diplodocus/issues/61)
- **deps:** update rust crate serde-saphyr to v3 (#66) ([`98cc8ee`](https://github.com/jolars/diplodocus/commit/98cc8eef52147149d95d722e3d8710f83e7ca44e))
- **deps:** update `panache-parser` to 0.37.1 ([`e548117`](https://github.com/jolars/diplodocus/commit/e548117ee3c52d8de9da668d326779abede5b50a)), refs [#57](https://github.com/jolars/diplodocus/issues/57)
- **deps:** update rust crate katex to v0.4.0 (#56) ([`447c635`](https://github.com/jolars/diplodocus/commit/447c635fe2dd1440aefe1ebcf20c22875985e94c))
- **deps:** update cargo dependencies (#54) ([`469ff64`](https://github.com/jolars/diplodocus/commit/469ff644ded0d585abe4c0e556e18c6d2e72bea4))
- **deps:** update `reqwest` to 0.13.5 ([`700a537`](https://github.com/jolars/diplodocus/commit/700a5378b4828f7d4fcb0cd31ca15a2eda96005f)), refs [#59](https://github.com/jolars/diplodocus/issues/59)
- **preview:** ignore unrelated files in parent watches ([`6449f70`](https://github.com/jolars/diplodocus/commit/6449f705e8f9551a0e1dee9d0330bdde8af1c3c1))

## [0.22.0](https://github.com/jolars/diplodocus/compare/v0.21.0...v0.22.0) (2026-12-08)

### Breaking changes

- scope sidebars to documentation sections ([`6353c8e`](https://github.com/jolars/diplodocus/commit/6353c8ecc59dc2bcc49a77b936e59fdfc46b07f1))

### Features

- scope sidebars to documentation sections ([`6353c8e`](https://github.com/jolars/diplodocus/commit/6353c8ecc59dc2bcc49a77b936e59fdfc46b07f1))

### Bug Fixes

- separate adjacent API menu highlights ([`c6b56cb`](https://github.com/jolars/diplodocus/commit/c6b56cbec331b2241d2cce4f90efbd3ebedb8bd0))
- center landing page actions on small screens ([`d1f5acf`](https://github.com/jolars/diplodocus/commit/d1f5acfc0d55e0cfedfd8a8fe97725eb69d89736))
- center landing page hero text on small screens ([`b5bdad7`](https://github.com/jolars/diplodocus/commit/b5bdad75a1d5e4cbf96f35eacc61a37124ddb249))

## [0.21.0](https://github.com/jolars/diplodocus/compare/v0.20.0...v0.21.0) (2026-12-05)

### Features

- extract JavaScript and TypeScript API documentation ([`197a3cf`](https://github.com/jolars/diplodocus/commit/197a3cf309db95e73bc7d34dba0714b22d4c57bc))
- bundle man pages and completions in release archives ([`7e2d5af`](https://github.com/jolars/diplodocus/commit/7e2d5af3e8f068ad61d16fabc3d3e81785fc0764))
- generate man pages and shell completions ([`54bc3e1`](https://github.com/jolars/diplodocus/commit/54bc3e17bd24b7547793c2f061453154a214199b))
- add a built-in 404 page ([`9c54acd`](https://github.com/jolars/diplodocus/commit/9c54acd8fa8ae115d232d155ec46f15601785ad4))

### Bug Fixes

- restore client navigation after rendering the 404 page ([`d19ff25`](https://github.com/jolars/diplodocus/commit/d19ff25180cf54345999688b499bdd54765ea838))
- keep site navigation on the 404 page ([`e768588`](https://github.com/jolars/diplodocus/commit/e7685880a24c2a46a2fe9e08ddde202ae6a34b22))
- remove stale CLI watch path from preview tasks ([`ff1ea06`](https://github.com/jolars/diplodocus/commit/ff1ea0606e19ea291a0a5b37071ca7036679067a))

## [0.20.0](https://github.com/jolars/diplodocus/compare/v0.19.0...v0.20.0) (2026-12-03)

### Features

- run QMD cells against local Python and R packages ([`d41e793`](https://github.com/jolars/diplodocus/commit/d41e7933ae850e028703f6320bacdf1a5c39b33a))

### Bug Fixes

- update the Vite override to 6.4.5 ([`560e175`](https://github.com/jolars/diplodocus/commit/560e17559cfd78c7759e18087c5d7d9136c03f5b))
- initialize the guide validation content configuration ([`c03b779`](https://github.com/jolars/diplodocus/commit/c03b7798f6f9a29c6ec85267f68fb4c7d3ef71e3))
- stage the release manifest before artifact upload ([`3f05761`](https://github.com/jolars/diplodocus/commit/3f05761fd0965481f1181d67c200bbc3342770d9))

## [0.19.0](https://github.com/jolars/diplodocus/compare/v0.18.0...v0.19.0) (2026-12-03)

### Breaking changes

- switch to quarto/pandoc markdown as default flavor ([`d9a1fd4`](https://github.com/jolars/diplodocus/commit/d9a1fd4da318554df753808b4ad6e7a5f343d100))

### Features

- default generated Markdown to Quarto and Pandoc ([`49b1de3`](https://github.com/jolars/diplodocus/commit/49b1de34bcb0a795e7720ed3c3d62ce1aacbd619))
- generate Markdown pages from configured commands ([`f156a0f`](https://github.com/jolars/diplodocus/commit/f156a0f62462dbb993116aa8e5f18d1019c460d9))
- switch to quarto/pandoc markdown as default flavor ([`d9a1fd4`](https://github.com/jolars/diplodocus/commit/d9a1fd4da318554df753808b4ad6e7a5f343d100))

## [0.18.0](https://github.com/jolars/diplodocus/compare/v0.17.0...v0.18.0) (2026-11-29)

### Breaking changes

- run Python and R examples in Markdown guides ([`cb4ebd7`](https://github.com/jolars/diplodocus/commit/cb4ebd714b98085b5d2ba2958a7c9f45c6fecdf0))
- **config:** simplify project and package documentation sources ([`9535876`](https://github.com/jolars/diplodocus/commit/953587678d50ab35c9ea9660d9215c7cda59fbc1))

### Features

- add an opt-in Ask AI widget to the built-in theme ([`360817b`](https://github.com/jolars/diplodocus/commit/360817b552136a1f7e7e447f4a184ffe6344f1d3))
- run Python and R examples in Markdown guides ([`cb4ebd7`](https://github.com/jolars/diplodocus/commit/cb4ebd714b98085b5d2ba2958a7c9f45c6fecdf0))
- support Markdown source paths in sidebar links ([`0204cba`](https://github.com/jolars/diplodocus/commit/0204cba2c7fe5fe4cbe17539b26af900418f067c))
- infer sidebar labels from page titles ([`7c11285`](https://github.com/jolars/diplodocus/commit/7c112850dbd5388c99ec1fbeffdc850e8a936845))
- support zero-config R package sites ([`9a34c98`](https://github.com/jolars/diplodocus/commit/9a34c98a51ac0df167a775c8724bdc9a650ec622))
- **config:** simplify project and package documentation sources ([`9535876`](https://github.com/jolars/diplodocus/commit/953587678d50ab35c9ea9660d9215c7cda59fbc1))
- **ui:** improve CLI progress reporting ([`4504e39`](https://github.com/jolars/diplodocus/commit/4504e39c4f21afe44e736f126b07c383832fd3aa))
- **ui:** drop hardcoded spaces in CLI output ([`e17db59`](https://github.com/jolars/diplodocus/commit/e17db59a9c2fe72514e42f88f7239fe29e1e9499))

### Bug Fixes

- stop orphaned browser test servers and pace preview polling ([`aa47df5`](https://github.com/jolars/diplodocus/commit/aa47df59600748e584ec278ac3b28efab4574478))
- distinguish nested sidebar groups visually ([`9735d5d`](https://github.com/jolars/diplodocus/commit/9735d5dbe3886e0ebcbe0b0b62ed51e2b36fa85d))
- **ui:** remove gap beside search button ([`965eaf0`](https://github.com/jolars/diplodocus/commit/965eaf07456c3a0b69c8c1395d90369861ce07b0))

### Performance Improvements

- update Markdown previews in place ([`3a19a86`](https://github.com/jolars/diplodocus/commit/3a19a8680627de38070ae3358cb7bddd87e2cf3f))
- reduce Markdown preview save latency ([`452b811`](https://github.com/jolars/diplodocus/commit/452b811ea935149b72fc50860993722caaa83127))
- render `serve` previews without publishing snapshots ([`24bf310`](https://github.com/jolars/diplodocus/commit/24bf31055c8b7af70d89766576d4d56d1f64cfa0))
- speed up preview ([`560957e`](https://github.com/jolars/diplodocus/commit/560957e48fa91d1bb4a356abd48b33eb88e30653))

## [0.17.0](https://github.com/jolars/diplodocus/compare/v0.16.0...v0.17.0) (2026-11-24)

### Features

- **web:** add language and platform icons to tabsets ([`91fee32`](https://github.com/jolars/diplodocus/commit/91fee3264a5eb40cc85849bd26bb472c0f790ebc))
- **ui:** rename ecosystem specifier from page breadcrumbs ([`afdaa0f`](https://github.com/jolars/diplodocus/commit/afdaa0f14d06fc1cb78a056108896f9cda0644df))
- **site:** support per-page `robots` directives ([`a6c3518`](https://github.com/jolars/diplodocus/commit/a6c35189624b9639d395a1f2d4435abb4a058068))
- expose fragment inventory before rendering ([`ab503ca`](https://github.com/jolars/diplodocus/commit/ab503ca550110040f1305ce89e794eb24409571c))
- publish Windows ARM64 builds ([`97495ed`](https://github.com/jolars/diplodocus/commit/97495ed1e780c80f9e0274656db6e8157a11e591))
- publish Diplodocus on npm ([`0678803`](https://github.com/jolars/diplodocus/commit/06788033d7916e379fe5929a16d2688706fa746d))
- publish Diplodocus on PyPI ([`1212226`](https://github.com/jolars/diplodocus/commit/12122261bbe28d78ba2d2af68d4d3751c7b99864))
- **site:** add Umami analytics integration ([`f19fcdf`](https://github.com/jolars/diplodocus/commit/f19fcdfdc0e86f5b6e7b0d4d627b6bad7ece6287)), closes [#38](https://github.com/jolars/diplodocus/issues/38)
- **search:** add a search dialog with section previews ([`d824ae2`](https://github.com/jolars/diplodocus/commit/d824ae2e9222e7bb5a5fe09ac2eaaec0fa39554c))
- **components:** add loading states and reserve layout space ([`eb067a1`](https://github.com/jolars/diplodocus/commit/eb067a129f6ace6672f4a93bdd3b018a125fa528))
- **style:** modify padding for full pages ([`04cec86`](https://github.com/jolars/diplodocus/commit/04cec8683d3996b4eef3abeb338d4bf40c357d8c))
- **site:** support public asset directories and site-wide CSS and scripts ([`f7d1e69`](https://github.com/jolars/diplodocus/commit/f7d1e694fd12e1821891f5a3fa1d9aedf8650482))
- **style:** remove default glow behind logo ([`38e397d`](https://github.com/jolars/diplodocus/commit/38e397d864e756319007a36859f0c06043388b91))
- support dedicated navbar logos and dark mode variants ([`cb9386e`](https://github.com/jolars/diplodocus/commit/cb9386e5c9a41209619359a8748923d7055921fb))

### Bug Fixes

- anchor search dialog ([`8b9a568`](https://github.com/jolars/diplodocus/commit/8b9a56880b578b72afa4bf972669ac44932564eb))
- **web:** keep tab widths stable when switching tabs ([`c427324`](https://github.com/jolars/diplodocus/commit/c4273240928b5fe3b0985b685e90d7f5ecd8d2d7))
- **web:** focus the page heading after navigation ([`339878e`](https://github.com/jolars/diplodocus/commit/339878e72fc1d08c55ae4aedc1373ca491853993))
- omit HTML comments from rendered Markdown ([`7349a1a`](https://github.com/jolars/diplodocus/commit/7349a1ae609203e78f544fc49699bf5706652dd5))
- report failed input verification checks ([`499fb9c`](https://github.com/jolars/diplodocus/commit/499fb9c15941572301973587eb7b7b5ea1297125))
- **flake:** if sqlite3 integration ([`90c896c`](https://github.com/jolars/diplodocus/commit/90c896c327036380787c4d230f35cfcf09e23603))
- **ci:** stabilize preview shutdown and browser fixtures ([`cc6c9e3`](https://github.com/jolars/diplodocus/commit/cc6c9e316e579bf84bad071c20a11a3c689d9614))
- **site:** resolve `srcset` before client-side navigation ([`dbdc4f5`](https://github.com/jolars/diplodocus/commit/dbdc4f541385604687ed71e263ea0d0b10f966bd))
- **cli:** prevent progress redraws from wrapping on echoed input ([`3b75f76`](https://github.com/jolars/diplodocus/commit/3b75f76a67ab2eb141fcc76a567ec0d228cdde3e))
- **theme:** restore automatic mode when the toggle matches the system ([`110a4c6`](https://github.com/jolars/diplodocus/commit/110a4c6dce01e6bb1a6d79749662acf77ae299fb))
- **rust:** skip generated environment entries during discovery ([`a0634a7`](https://github.com/jolars/diplodocus/commit/a0634a7b3376bc7aabe42f9db896d668ee25c0dd))

### Performance Improvements

- **web:** emit only used tab icons ([`3c8497e`](https://github.com/jolars/diplodocus/commit/3c8497e59728db399adc0a9e64f43a68fdeb38f3))
- **python:** narrow verification for uncached API results ([`da58099`](https://github.com/jolars/diplodocus/commit/da580993e47d825569f9b2260ec68fa896f9fb6e))
- **assembly:** run independent API extractors concurrently ([`87a81c2`](https://github.com/jolars/diplodocus/commit/87a81c28d77a10f432d7959d67fbaf41e125b3a2))

## [0.16.0](https://github.com/jolars/diplodocus/compare/v0.15.0...v0.16.0) (2026-11-23)

### Features

- make homepage feature links optional ([`fbc4472`](https://github.com/jolars/diplodocus/commit/fbc4472143bd991a7df3fb4a54380b1b8ef16a89))

## [0.15.0](https://github.com/jolars/diplodocus/compare/v0.14.0...v0.15.0) (2026-11-20)

### Breaking changes

- use native API discovery for workspace assembly ([`e1fe995`](https://github.com/jolars/diplodocus/commit/e1fe995ca3374f8718183abac6e6e4d3be218d07))

### Features

- add per-instance props to browser components ([`8390f4e`](https://github.com/jolars/diplodocus/commit/8390f4ec7e2980b31479e8aadf14a150752685a6))
- support verbatim code includes ([`4a26160`](https://github.com/jolars/diplodocus/commit/4a26160a80a1265ca60c413802326f4b3a476c64))
- import pinned GitHub release bundles ([`6483b2e`](https://github.com/jolars/diplodocus/commit/6483b2e12fbaae777cf0b9be551b90084c0dbdd7))
- compose documentation from local package bundles ([`6c5a95e`](https://github.com/jolars/diplodocus/commit/6c5a95ee63c8c271a233af0a9d377012af4d15d6))
- extract Julia APIs through native discovery ([`2697ce4`](https://github.com/jolars/diplodocus/commit/2697ce4cc6909a18a80abc3f33b202398c2b89ee))
- extract Python APIs through Sphinx ([`196a710`](https://github.com/jolars/diplodocus/commit/196a710febf038602e7643f4983b730827c0ca67))
- make the development loop incremental ([`2a70b78`](https://github.com/jolars/diplodocus/commit/2a70b78376ccf6f7a77ac43376a9ac80db8904b1))
- add native R and roxygen2 workflow ([`e03de3c`](https://github.com/jolars/diplodocus/commit/e03de3c5cee491e620eb6af368983ece26d8de53))
- **home:** support external action links ([`43e8643`](https://github.com/jolars/diplodocus/commit/43e86434e2b72e8767d8029a1b1fee611bc25ec3))
- **navigation:** group API links in a dropdown by default ([`498ceeb`](https://github.com/jolars/diplodocus/commit/498ceeba45b49359ec3d6a623534021e055a2fc9))

### Bug Fixes

- use native API discovery for workspace assembly ([`e1fe995`](https://github.com/jolars/diplodocus/commit/e1fe995ca3374f8718183abac6e6e4d3be218d07))
- preserve source and native cache dependencies ([`4d0cd4f`](https://github.com/jolars/diplodocus/commit/4d0cd4f70d05a7c0e69392364a2f3f7e9221be12))
- **rendering:** isolate table styles and support keyboard scrolling ([`b277bc6`](https://github.com/jolars/diplodocus/commit/b277bc65e5ed4ed49a99dc02a817fc28359facea))
- align HTML parser and DOM dependency versions ([`8d99935`](https://github.com/jolars/diplodocus/commit/8d9993546bc11768b453f0506e1f5107062f0707))
- keep preview responsive to shutdown signals ([`31cd53d`](https://github.com/jolars/diplodocus/commit/31cd53de1eb4020f798c5e6c3a9449d521b1102f)), fixes [#36](https://github.com/jolars/diplodocus/issues/36)

## [0.14.0](https://github.com/jolars/diplodocus/compare/v0.13.1...v0.14.0) (2026-11-11)

### Breaking changes

- distinguish wide and full page layouts ([`5626179`](https://github.com/jolars/diplodocus/commit/5626179a5c662ad157d99e80e7711b4f58d4cb82))

### Features

- enable executable QMD includes ([`68d5159`](https://github.com/jolars/diplodocus/commit/68d5159e7a79bdf6ca2c8fad384dbf7b51ba2f66))
- **cli:** add progress reporting and terminal styling ([`9dac697`](https://github.com/jolars/diplodocus/commit/9dac697a74afe5051316b0a6a9079afcef24a317))
- **ui:** remove back-to-top on larger screens ([`e3fb562`](https://github.com/jolars/diplodocus/commit/e3fb562a559b0db7d548c6cf034c5c9775fb627a))
- distinguish wide and full page layouts ([`5626179`](https://github.com/jolars/diplodocus/commit/5626179a5c662ad157d99e80e7711b4f58d4cb82))
- add repository dropdown and header selection ([`8bec8f9`](https://github.com/jolars/diplodocus/commit/8bec8f9208bc71acbc332cc30c01cfe23e317d71))
- expand authored Markdown includes ([`abee604`](https://github.com/jolars/diplodocus/commit/abee60483e2d1802a83c40c71032c59d69720ddc))
- add optional browser opening to serve ([`42abf3d`](https://github.com/jolars/diplodocus/commit/42abf3d6490bf067ddda249b6851c6eb99fbb862))
- support legacy fragment aliases ([`f981d15`](https://github.com/jolars/diplodocus/commit/f981d15f22f96afc5f8a0ddfe1ad09c0e2563a76))
- support per-page site metadata ([`0d51c29`](https://github.com/jolars/diplodocus/commit/0d51c290d3d8ff0ecc722f2abb17b10a01be8b31))
- declare public site assets and icons ([`dcf1bcb`](https://github.com/jolars/diplodocus/commit/dcf1bcb74d7ee4b3a0c7c7d8f410d16dce4ee49e))
- add Doxygen C++ extractor ([`5d4eddd`](https://github.com/jolars/diplodocus/commit/5d4eddd697e74ce23623471ef42c61f180b8ca4c))

### Bug Fixes

- **tests:** disambiguate repository navigation heading ([`1c104c4`](https://github.com/jolars/diplodocus/commit/1c104c414a23d48cd51d4ddeefc58d448f377bab))
- allow more time for browser server startup ([`7e1a8d6`](https://github.com/jolars/diplodocus/commit/7e1a8d650ff886d0f6fa8fd8601d8452f960ee9c))
- retain Markdown include source maps in snapshots ([`8851f08`](https://github.com/jolars/diplodocus/commit/8851f089560aa4e091f3991a5c949e1770d23a63))
- watch unresolved Markdown includes ([`04a80f9`](https://github.com/jolars/diplodocus/commit/04a80f9dc3b9a2d3dd5fb55bc04982f4363938c9))
- resolve resources relative to Markdown includes ([`01a3e3e`](https://github.com/jolars/diplodocus/commit/01a3e3efc139d326d4b07a813ef798aa7d7cc849))
- handle Markdown continuation prefixes ([`1469f66`](https://github.com/jolars/diplodocus/commit/1469f66262b4b662c3b190d14775e859454bc12a))
- support static SVG figures through conversion ([`64f326f`](https://github.com/jolars/diplodocus/commit/64f326f05e7e63d0fc5b097f1906839c991d40b0))
- preserve Doxygen diagram settings ([`22a79ff`](https://github.com/jolars/diplodocus/commit/22a79ffc55a8d9ce3947dd6d77835defd987fe8c))
- preserve arguments in deprecated Rd topics ([`1360f50`](https://github.com/jolars/diplodocus/commit/1360f50b2d5d7a25c81a69e1ca86ed108347a9f8))
- accept ellipsis in Rd argument labels ([`b835e61`](https://github.com/jolars/diplodocus/commit/b835e613ef59b1a3b952ed0fb152dad4669a44d7))

## [0.13.1](https://github.com/jolars/diplodocus/compare/v0.13.0...v0.13.1) (2026-11-10)

### Bug Fixes

- use supported macOS runner for releases ([`92350eb`](https://github.com/jolars/diplodocus/commit/92350eb1d48399af3591546d8d0f0b6804d4b130))

## [0.13.0](https://github.com/jolars/diplodocus/compare/v0.12.1...v0.13.0) (2026-11-09)

### Features

- support Documenter HTML disclosures ([`10f0ea2`](https://github.com/jolars/diplodocus/commit/10f0ea285df227fd73ea1fa23788ca9ebce73078))
- support explicit Julia extension sources ([`2273914`](https://github.com/jolars/diplodocus/commit/22739142930b54c1e3dd47e9f29719301aa94e93))
- **css:** move chevrons in sidebar nav ([`0a662f8`](https://github.com/jolars/diplodocus/commit/0a662f89b6bbf8491934a1d00aaefdc615c94a33))

### Bug Fixes

- group Julia fields on type pages ([`30b6a06`](https://github.com/jolars/diplodocus/commit/30b6a069e05141dbf9da21d5659ed58bc03838e6))
- **test:** wait for VitePress reloads ([`32fdc44`](https://github.com/jolars/diplodocus/commit/32fdc4472f26c35b023f43e8bad860af5928cc4f))

## [0.12.1](https://github.com/jolars/diplodocus/compare/v0.12.0...v0.12.1) (2026-11-05)

### Bug Fixes

- support remote images in authored docs ([`c47ee40`](https://github.com/jolars/diplodocus/commit/c47ee40567b08af42ba9eb8cd4214a2934f254bb))
- define Julia API discovery ([`afc23a1`](https://github.com/jolars/diplodocus/commit/afc23a11a3440984768a8abfaedc4444c96a56f4))

## [0.12.0](https://github.com/jolars/diplodocus/compare/v0.11.0...v0.12.0) (2026-10-29)

### Breaking changes

- support explicit Documenter API selection ([`d962dfe`](https://github.com/jolars/diplodocus/commit/d962dfe095aaea2481b751218c8c7a1e8faca2d7))
- execute native Documenter examples ([`0444697`](https://github.com/jolars/diplodocus/commit/0444697efe68a2f8af9e2dada8726458f5b77d80))
- support authored Documenter pages ([`f51d7a2`](https://github.com/jolars/diplodocus/commit/f51d7a2c7d0f91bcd734385b3f3036a1e26bf9c0))

### Features

- support explicit Documenter API selection ([`d962dfe`](https://github.com/jolars/diplodocus/commit/d962dfe095aaea2481b751218c8c7a1e8faca2d7))
- execute native Documenter examples ([`0444697`](https://github.com/jolars/diplodocus/commit/0444697efe68a2f8af9e2dada8726458f5b77d80))
- support authored Documenter pages ([`f51d7a2`](https://github.com/jolars/diplodocus/commit/f51d7a2c7d0f91bcd734385b3f3036a1e26bf9c0))
- add portable page redirects ([`22f4df3`](https://github.com/jolars/diplodocus/commit/22f4df335f58779fbe18042b473047b80ca4cb88))
- default to no arrows on actions on landing page ([`0b95558`](https://github.com/jolars/diplodocus/commit/0b95558ad5d707721ddbdba2453e28e9ff5085c0))

### Bug Fixes

- adopt Fatou 0.9.0 for Julia Markdown ([`7ac952b`](https://github.com/jolars/diplodocus/commit/7ac952b8e29d7af220199d6e26dc7873f716aaa4))
- prepare Julia list fences for Fatou release ([`70d5758`](https://github.com/jolars/diplodocus/commit/70d57582d193291965ce45e612c48fa253c65cb3))
- correct Julia lists and validate Eunoia exports ([`b1c5275`](https://github.com/jolars/diplodocus/commit/b1c52753b7408bdfaa92b8bc228ae9df210ba101))
- reduce hero rendering size, fix changelog links ([`c7fd63b`](https://github.com/jolars/diplodocus/commit/c7fd63b0e2d49526c1bf56ce8404ee6e88b84612))

## [0.11.0](https://github.com/jolars/diplodocus/compare/v0.10.0...v0.11.0) (2026-10-28)

### Features

- support portable browser components ([`d3260c1`](https://github.com/jolars/diplodocus/commit/d3260c1e942f04bf6f6d7f1e4bd7f3c42a299886))
- add configurable nested sidebars ([`f677d82`](https://github.com/jolars/diplodocus/commit/f677d820a4e613161c87fd4e8b75b071fe17931c))

## [0.10.0](https://github.com/jolars/diplodocus/compare/v0.9.0...v0.10.0) (2026-10-27)

### Features

- support single-file content collections ([`c7623d6`](https://github.com/jolars/diplodocus/commit/c7623d619d2e8ccde43f85b8cf83a9972f627108))
- add light and dark theme selection ([`1cfe52f`](https://github.com/jolars/diplodocus/commit/1cfe52fc9a200bc32d259b2beb97ecd0a6cd3718))
- support full-width page layouts ([`a46b2d3`](https://github.com/jolars/diplodocus/commit/a46b2d35d1d8bae1fbac16917a7c22951ce420f7))

## [0.9.0](https://github.com/jolars/diplodocus/compare/v0.8.0...v0.9.0) (2026-10-27)

### Features

- render math in GFM documentation ([`1bc0793`](https://github.com/jolars/diplodocus/commit/1bc07934e586ecdf46fe48e137400e033ba9ae03))

### Bug Fixes

- **security:** override miniflare's undici dep ([`adbf07a`](https://github.com/jolars/diplodocus/commit/adbf07a6b6d39d3938f2ffd6558c661dbbefc507))

## [0.8.0](https://github.com/jolars/diplodocus/compare/v0.7.0...v0.8.0) (2026-10-26)

### Features

- **web:** add package summaries ([`5fff829`](https://github.com/jolars/diplodocus/commit/5fff8294fa301c668ad3722fda5d1f60f6b29ae7))

### Bug Fixes

- defer history writes until scrolling pauses ([`71f6bcf`](https://github.com/jolars/diplodocus/commit/71f6bcf842b8e52b5a1620c76d444c92617a5b49))

## [0.7.0](https://github.com/jolars/diplodocus/compare/v0.6.0...v0.7.0) (2026-10-23)

### Features

- generate responsive image variants ([`fdda840`](https://github.com/jolars/diplodocus/commit/fdda84086422b3df1173f5a50ecdae264d4bde2a))
- add intrinsic image dimensions ([`10acd4c`](https://github.com/jolars/diplodocus/commit/10acd4c2bc3d9ec2db16015dfc9878a33cdb91b9))
- allow declaring navigation for collections ([`e80a574`](https://github.com/jolars/diplodocus/commit/e80a5740fa667e4cedf98e1969bfb9480c37ea88))
- **web:** add icons for features ([`a001aae`](https://github.com/jolars/diplodocus/commit/a001aae86941037e53277721312605de51b7578e))

### Bug Fixes

- **ci:** include home in resolved content assertion ([`7d5eb67`](https://github.com/jolars/diplodocus/commit/7d5eb67e345c9f42cbcf0cb16acbf0e9a53670a3))
- **ci:** allow icons in home action assertion ([`119d521`](https://github.com/jolars/diplodocus/commit/119d521a07928631e74d0c8f122234c1e03f8634))
- **web:** fix transparent part of top navbar ([`025aaaa`](https://github.com/jolars/diplodocus/commit/025aaaa5a88785f898067f73c08bb62b1bf3c73a))
- **ui:** fix misalignment in "back to top" ([`d669397`](https://github.com/jolars/diplodocus/commit/d66939794cb7de3dbdb4e4c6e70c586f98ee113b))

### Performance Improvements

- **tests:** reduce repeated runtime execution ([`3e26693`](https://github.com/jolars/diplodocus/commit/3e26693eebcc6074581f6214cd5e3655685e62e9))

## [0.6.0](https://github.com/jolars/diplodocus/compare/v0.5.0...v0.6.0) (2026-10-23)

### Breaking changes

- **config:** replace TOML configuration with YAML ([`00f9bbd`](https://github.com/jolars/diplodocus/commit/00f9bbd89987e2715e8c617585292252723f1bde))

### Features

- **config:** replace TOML configuration with YAML ([`00f9bbd`](https://github.com/jolars/diplodocus/commit/00f9bbd89987e2715e8c617585292252723f1bde))
- **docs:** add a separate Reference section ([`e7838f1`](https://github.com/jolars/diplodocus/commit/e7838f1d5b8ab9597c2547e6b25f93905742f5af))
- **web:** redesign menu for mobile phones ([`7cd7277`](https://github.com/jolars/diplodocus/commit/7cd727712b0b0b545df4bfc358e172b812bf0414))
- **web:** improve navigation for mobile phones ([`55aba71`](https://github.com/jolars/diplodocus/commit/55aba71d966ea9ebc105966de2f50cb4e1852328))
- **ui:** redesign navbar and landing page ([`4b1f5b0`](https://github.com/jolars/diplodocus/commit/4b1f5b0b96677f5d1efed923d96a276ff9672b71))

### Bug Fixes

- **ci:** update docs test and patch Vite ([`dd9f5db`](https://github.com/jolars/diplodocus/commit/dd9f5db7154e61f3d37da3b5ebcf12b47afa6220))

## [0.5.0](https://github.com/jolars/diplodocus/compare/v0.4.0...v0.5.0) (2026-10-20)

### Features

- **ui:** add landing pages with a shared navbar ([`d9a6337`](https://github.com/jolars/diplodocus/commit/d9a633757c0ae72c3c13f3a289d4d8aa5e13d46d))
- **web:** add persistent client-side navigation ([`4f6efd8`](https://github.com/jolars/diplodocus/commit/4f6efd87895e0f586e90589cd7d3c6c0d8cb0734))
- **web:** separate code output from source ([`ea95010`](https://github.com/jolars/diplodocus/commit/ea95010e913908ac40bbf12be13c08aa61fccfc3))
- **web:** add tabsets ([`97243ee`](https://github.com/jolars/diplodocus/commit/97243ee9d68741635e2dea7f79c13748246c003f))
- add Rust documentation extraction ([`38ebc2a`](https://github.com/jolars/diplodocus/commit/38ebc2a1dc4b39944f21d228c517f08de9e1b19e))

### Bug Fixes

- format long signatures across parameter lines ([`954cc4c`](https://github.com/jolars/diplodocus/commit/954cc4cd18bbf522278f057e5640e8e81ffe8dce))
- remove copy buttons from API signatures ([`1dfb576`](https://github.com/jolars/diplodocus/commit/1dfb576734a0b870fc370936334fa471f0bcc018))
- stop flickering title ([`71d87ca`](https://github.com/jolars/diplodocus/commit/71d87ca43162e2c9edb65246c56ecd9ab239433c))
- validate every Julia checkout during extraction ([`737d195`](https://github.com/jolars/diplodocus/commit/737d195c897a0f0dab2649f4663c88621dc85a03))
- validate Python checkouts without doctests ([`2f434bc`](https://github.com/jolars/diplodocus/commit/2f434bcbea189a5e436ae1929102d686cc2c5ee6))
- restore documentation and VitePress CI checks ([`78bb2cb`](https://github.com/jolars/diplodocus/commit/78bb2cbffaffbaec5748d0ae6a9b0e70e9c1e5a6))
- improve site accessibility and preview reloads ([`7c4bca9`](https://github.com/jolars/diplodocus/commit/7c4bca9c8cec96de9c10e0833f9cc8e26e678476))
- **ui:** fix sidebar spacing ([`cf41c05`](https://github.com/jolars/diplodocus/commit/cf41c05d423d704daf126d2c84e4fda146163785))

## [0.4.0](https://github.com/jolars/diplodocus/compare/v0.3.0...v0.4.0) (2026-10-16)

### Features

- add watched extraction and VitePress example ([`ca4d8cf`](https://github.com/jolars/diplodocus/commit/ca4d8cf0c53ca86edb59cf9a96c1c147712aaa0e))
- support Markdown content negotiation ([`20ca2b0`](https://github.com/jolars/diplodocus/commit/20ca2b06340ec87f722fb5e7159a889b85d47dea))
- support Open Graph preview images ([`5b58724`](https://github.com/jolars/diplodocus/commit/5b58724d0ff8e133a3d8c33bdbe5f018bb5b08b1))
- host installers on diplodocus.cc ([`5a5b1cb`](https://github.com/jolars/diplodocus/commit/5a5b1cbf633b79de8d413dd7b0a5d46212f3a96a))
- switch to definition lists ([`2bd6311`](https://github.com/jolars/diplodocus/commit/2bd6311a18ae7e46a1bb6f86da8a396197f894ab))

### Bug Fixes

- align integration tests with current output ([`7b3fad7`](https://github.com/jolars/diplodocus/commit/7b3fad7f0a4c5c41df26edae3c5417ce90cac1ce))
- combine Julia function and method documentation ([`919f785`](https://github.com/jolars/diplodocus/commit/919f7853596fcb23ebd65429d508ba32d9a8355b))
- increase monospace font size ([`eb31b63`](https://github.com/jolars/diplodocus/commit/eb31b63fb4c6df9fcf2235906a128125e532da1e))
- **ui:** reduce margin in code snippets ([`8132d1e`](https://github.com/jolars/diplodocus/commit/8132d1e993c5a9c49b5622ff7bf1130b7e77b588))
- share description lists across API extractors ([`f2fcd58`](https://github.com/jolars/diplodocus/commit/f2fcd58a21c82a379a4381dae23890eb1d746849))

### Performance Improvements

- reduce test execution overhead ([`0a838f4`](https://github.com/jolars/diplodocus/commit/0a838f49a66dcb7161d3f2962aeeb56d1a227e83))

## [0.3.0](https://github.com/jolars/diplodocus/compare/v0.2.0...v0.3.0) (2026-10-15)

### Features

- add a flake for building diplodocus ([`487e1c0`](https://github.com/jolars/diplodocus/commit/487e1c0a661e6857fceb4a6624df10e2349acb2a))
- add binaries to releases ([`41eef5b`](https://github.com/jolars/diplodocus/commit/41eef5b3e3fcd06f23abbbdf6ef40f319bcba2c5))
- **python:** support embedded API references ([`72c8f35`](https://github.com/jolars/diplodocus/commit/72c8f353f4a597119213f200721f9bd250a1c7f6))

## [0.2.0](https://github.com/jolars/diplodocus/releases/tag/v0.2.0) (2026-10-15)

### Breaking changes

- use kebab-case configuration keys ([`360b0d6`](https://github.com/jolars/diplodocus/commit/360b0d68f02b1572d66c1c915b100656e12234fc))
- **snapshots:** retain presentation defaults ([`007866b`](https://github.com/jolars/diplodocus/commit/007866b793424d4baef55ad86fb1358df565b9e4))

### Features

- add snapshot fragments and Eunoia integration ([`fb3709f`](https://github.com/jolars/diplodocus/commit/fb3709fd8092f6914658981373299f910b201916))
- execute Python and Julia API doctests ([`8c79eea`](https://github.com/jolars/diplodocus/commit/8c79eeae24abf2fceea15886cc66c22a0d4d1d6d))
- **r:** improve reference presentation ([`d1c5862`](https://github.com/jolars/diplodocus/commit/d1c586226bbacc520ed85b43863c8170df969845))
- add offline datamonger example ([`1d0f387`](https://github.com/jolars/diplodocus/commit/1d0f387b7380e4c7e5373a4f4bb83e25adaa8211))
- **r:** support constants and deprecated help topics ([`514eca2`](https://github.com/jolars/diplodocus/commit/514eca2269ed10d22085ef1dbd141b86d6249d84))
- support R Markdown vignettes ([`dd35393`](https://github.com/jolars/diplodocus/commit/dd35393d258f8192b66c66564fd0ff10f1e048e7))
- execute Rd examples during extraction ([`0f2c836`](https://github.com/jolars/diplodocus/commit/0f2c83618cbcce7aa5f46879cee952cf23235387))
- **r:** present complete shared help topics ([`5288d97`](https://github.com/jolars/diplodocus/commit/5288d971ac7f4c27958ba4ca9b380648e1d6b0fa))
- add build-time syntax highlighting ([`609aeba`](https://github.com/jolars/diplodocus/commit/609aeba4c4f9d77d1d3b440143ce6f510666913f))
- **ui:** add logo ([`719ea36`](https://github.com/jolars/diplodocus/commit/719ea364956bd5114c6211472a44359dcdebb9e8))
- **ui:** add a footer ([`4c50004`](https://github.com/jolars/diplodocus/commit/4c50004ac0007dc8777c85d9151a72ec7d2124dd))
- support structured R documentation ([`2727efe`](https://github.com/jolars/diplodocus/commit/2727efefd74a6700750e198fb72c1b57ba0cd82a))
- add R package landing pages ([`7697fe7`](https://github.com/jolars/diplodocus/commit/7697fe7579329b3a5833070afe9b1b2eeb0e759c))
- support R dataset documentation topics ([`63b291f`](https://github.com/jolars/diplodocus/commit/63b291ff3795619968491b36472fe3c65708fad2))
- update contract to require language and dependencies ([`6fdd42e`](https://github.com/jolars/diplodocus/commit/6fdd42ec9e59627500f9693eabba3ac0613dfe2e))
- resolve R generics from installed metadata ([`793112c`](https://github.com/jolars/diplodocus/commit/793112c873ba21bddfb05a6d77cdf2a7228b7fdc))
- add static Julia extractor ([`a6eeb3e`](https://github.com/jolars/diplodocus/commit/a6eeb3ec8ecf9627bbcf43479191a43197b89645))
- use kebab-case configuration keys ([`360b0d6`](https://github.com/jolars/diplodocus/commit/360b0d68f02b1572d66c1c915b100656e12234fc))
- generate sitemaps and crawler metadata ([`9b801a5`](https://github.com/jolars/diplodocus/commit/9b801a5505e3f91a19972720a61fd8364554e6b5))
- **ui:** redesign left sidebar, add code styling ([`724085b`](https://github.com/jolars/diplodocus/commit/724085b4547690750ae453d069f750d0f3bc71f8))
- improve UI ([`451fd73`](https://github.com/jolars/diplodocus/commit/451fd7376cce97789779a606885d5867530ac4f4))
- **dev:** add Playwright browser workflow ([`8e1f154`](https://github.com/jolars/diplodocus/commit/8e1f154f842c463fd264fa8fe806417c60ad48b5))
- **snapshots:** retain presentation defaults ([`007866b`](https://github.com/jolars/diplodocus/commit/007866b793424d4baef55ad86fb1358df565b9e4))
- **execution:** cache complete page results ([`7949c4c`](https://github.com/jolars/diplodocus/commit/7949c4c32e2ac8917c4d08b9382495147ec4841b))
- **commands:** add snapshot builds and watched serving ([`7909c10`](https://github.com/jolars/diplodocus/commit/7909c10175dd1982edacd674d483e897c0981769))
- **validation:** connect static workspace checks ([`a2565c4`](https://github.com/jolars/diplodocus/commit/a2565c41352ac58c062e70de97c5b8a4a16fbb5f))
- **assembly:** compose workspace execution attempts ([`a5591ea`](https://github.com/jolars/diplodocus/commit/a5591ea0680e89fc23c331b40eb24a3e05c3bcbf))
- **execution:** compose supervised page engine ([`4917619`](https://github.com/jolars/diplodocus/commit/491761948adaae84c1c1e741180c7638e01bee20))
- **execution:** retain validated output evidence ([`b86c68e`](https://github.com/jolars/diplodocus/commit/b86c68eefb34a3f4785a33015f0832172f7c76c8))
- **execution:** bind validated page records ([`36d93e0`](https://github.com/jolars/diplodocus/commit/36d93e0e19e5647d3749fc35888bb1d527c24e7f))
- **execution:** add identity and input snapshots ([`15d9c77`](https://github.com/jolars/diplodocus/commit/15d9c770737066a13294b3b831d5012a277b0a75))
- **execution:** validate generated HTML and Markdown ([`a39a7c2`](https://github.com/jolars/diplodocus/commit/a39a7c2c7d729666c9a998f2f54ff939404a3ef9))
- **execution:** stage content-addressed figures ([`b31b44c`](https://github.com/jolars/diplodocus/commit/b31b44cbf2f39fcc2d11c5ac6574f86023a9df0e))
- **execution:** parse inert output fragments ([`cfff657`](https://github.com/jolars/diplodocus/commit/cfff657d95be66bcd55dbc57a082f6793a8be8cd))
- **execution:** collect typed cell outputs ([`661f26c`](https://github.com/jolars/diplodocus/commit/661f26cc1b56e97b7e2dd9cc8af1944cac9acec8))
- **execution:** freeze output and cache interfaces ([`f22d73f`](https://github.com/jolars/diplodocus/commit/f22d73f68ac047526948b555a05d9ea1822bfbf0))
- prepare evaluation, echo, output, etc ([`5c56119`](https://github.com/jolars/diplodocus/commit/5c56119ecbf74180731a6d0a0e4c2aeb32e07ea7))
- validate and prepare QMD execution options ([`aa0b8ca`](https://github.com/jolars/diplodocus/commit/aa0b8ca155b7a219ad2c4ff1f5881eaa9a45a0d3))
- execute cells in page-scoped kernel sessions ([`30d99d3`](https://github.com/jolars/diplodocus/commit/30d99d3e608bfbe5f159616b138c9f2cf3ea17b7))
- add Jupyter kernel discovery and startup ([`823b021`](https://github.com/jolars/diplodocus/commit/823b0218426212b94d50f956c7cca3827c032b51))
- define authored execution contract ([`387b548`](https://github.com/jolars/diplodocus/commit/387b54856d5aad609ece7cab2eeeab53d1a7b806))
- implement static R extraction ([`3558b29`](https://github.com/jolars/diplodocus/commit/3558b298393cc690d7db608447867cd1c8a8d70b))
- complete static Python extraction ([`b279916`](https://github.com/jolars/diplodocus/commit/b27991621ff04079de5cbba1c2544c81b57438f0))
- reconcile Python public API identities ([`8648af2`](https://github.com/jolars/diplodocus/commit/8648af2971f41c831c487ab21a342abf92bd682b))
- translate Python docstrings into document IR ([`4026255`](https://github.com/jolars/diplodocus/commit/4026255f56baa88dcedff72865a58da76702fe63))
- parse Python package sources statically ([`bd439e7`](https://github.com/jolars/diplodocus/commit/bd439e756d4756b401ac87ed1567f8e12a827e66))
- define Python extraction diagnostics ([`ed38055`](https://github.com/jolars/diplodocus/commit/ed380557730e502a8ca7a52978cdb5ec7904157a))
- parse inert generated Markdown fragments ([`5680850`](https://github.com/jolars/diplodocus/commit/56808501f3c724c3b624eda7fcf02dcd46b0dc95))
- **ir:** add typed items and semantic identities ([`44521e2`](https://github.com/jolars/diplodocus/commit/44521e29bb4d30830040d87223ba0e63d01d8988))
- collect portable source provenance ([`ef0297a`](https://github.com/jolars/diplodocus/commit/ef0297ad64b40168a05a1ba4090ccf2ad840bfd0))
- define versioned workspace IR ([`b37f529`](https://github.com/jolars/diplodocus/commit/b37f52957b51d3feb73c81a3becdc15a69123077))
- validate workspace identities and references ([`e026408`](https://github.com/jolars/diplodocus/commit/e02640848b207a1ad5e2124551f0552805c9644d))
- define deterministic shared diagnostics ([`a8314f2`](https://github.com/jolars/diplodocus/commit/a8314f2ca32a43761f238f5a757fe686c314a7d5))
- resolve declared workspace paths ([`7db7f30`](https://github.com/jolars/diplodocus/commit/7db7f3051f5dfe42e0a7a0d5f171ab43811fecc3))
- enforce document execution authority ([`66117ed`](https://github.com/jolars/diplodocus/commit/66117ed8e2133a51a0e2e5beffcb1281923fd152))
- validate collection execution settings ([`b1351fe`](https://github.com/jolars/diplodocus/commit/b1351fe9abadeed0fc8cf82fe91404895e8049cc))
- parse workspace configuration ([`36967e2`](https://github.com/jolars/diplodocus/commit/36967e245aec74f20f5cfbc73c48324651d24518))
- rename to diplodocus ([`e02a466`](https://github.com/jolars/diplodocus/commit/e02a4662e598472ceacdec18757383fe82e5dfeb))
- add authored document adapter ([`2f8a825`](https://github.com/jolars/diplodocus/commit/2f8a8254ed9e1d6c188ad49ce0992c08936791d9))

### Bug Fixes

- resolve repository links in package documents ([`03ade23`](https://github.com/jolars/diplodocus/commit/03ade2344b4d76033c73eaaf901ba5d11ef66398))
- **r:** resolve package page overrides before parsing ([`03a7d11`](https://github.com/jolars/diplodocus/commit/03a7d11c60507748dcb15ee612de37e6a81faa58))
- recognize annotated Python type aliases ([`60c0732`](https://github.com/jolars/diplodocus/commit/60c0732880817ee46b8273091f151d07ee7d8c6b))
- add runtime extraction for julia ([`a360f35`](https://github.com/jolars/diplodocus/commit/a360f35a18a7ef79c546ef922b29a5cc72305a07))
- **python:** display public reexport names ([`8dce5cc`](https://github.com/jolars/diplodocus/commit/8dce5ccf0ab79d2c3e07964245d420745a0bd229))
- **python:** consolidate overload reference pages ([`2d60207`](https://github.com/jolars/diplodocus/commit/2d602074b9ad726bf77b38e74c63cd630939b47d))
- bound unsupported Rd rendering ([`6be5b2c`](https://github.com/jolars/diplodocus/commit/6be5b2cd7e6a0e6c75f03b953e6feac0234fd90f))
- avoid ephemeral kernel ports and refresh goldens ([`2e5ad62`](https://github.com/jolars/diplodocus/commit/2e5ad62c26a2f96ed173862034d87ab938615af1))
- **ui:** remove extra margin in large size ([`91c26c9`](https://github.com/jolars/diplodocus/commit/91c26c9f6617b018d1678e6f10d335452405c838))
- resolve R package documentation and base generics ([`c46a782`](https://github.com/jolars/diplodocus/commit/c46a7826c67a7ca681fe1544711a769c1e396c46))
- accept static R useDynLib declarations ([`3e45e32`](https://github.com/jolars/diplodocus/commit/3e45e328f4a1921e93a56d0b47840e2b43f12aab))
- parse Python bytes literals in static signatures ([`749d0f6`](https://github.com/jolars/diplodocus/commit/749d0f68f6607cc5d595c4003ed4c73de098918f))
- extract Python context managers statically ([`55b40cb`](https://github.com/jolars/diplodocus/commit/55b40cbb161576a5d234e70c586e69abc42425f4))
- **deps:** override vulnerable sharp ([`9aee591`](https://github.com/jolars/diplodocus/commit/9aee591577b3a5a65715e7cacaa0fbfbc1c7f565))
- **ci:** skip unregistered workers.dev route ([`f93eb3f`](https://github.com/jolars/diplodocus/commit/f93eb3f12f01a5d950baca96c10bbd78f27bcf29))
- **extract:** exclude generated storage from inputs ([`a5d00bd`](https://github.com/jolars/diplodocus/commit/a5d00bd20168d1d61e04cf42c1652930d1585949))
- **extract:** resolve generated Markdown links ([`2e533be`](https://github.com/jolars/diplodocus/commit/2e533be036dc92beb8bc3e7d78dcd5445a08b168))
- **snapshots:** guard atomic publication ([`3ec4dad`](https://github.com/jolars/diplodocus/commit/3ec4dada9b61472871bcecfb19a829d34f91de50))
- **snapshots:** enforce canonical record encoding ([`f785565`](https://github.com/jolars/diplodocus/commit/f785565da250213c174675ce6fb12c0ee9cd3367))
- **snapshots:** validate nested records and references ([`e57df27`](https://github.com/jolars/diplodocus/commit/e57df27f2b1dcba2e9ee2b2eaf215f939123a4d0))
- **tests:** stabilize release CI checks ([`334aa22`](https://github.com/jolars/diplodocus/commit/334aa22ecc71d61e3f3a3229cb6e4f8b3584d194)), refs [#1](https://github.com/jolars/diplodocus/issues/1)
- **execution:** bind startup to launch identity ([`b0f8bdd`](https://github.com/jolars/diplodocus/commit/b0f8bdd50028ea96a210d9f0c901ab67d4a39847))
- **execution:** enforce monotonic phase deadlines ([`b0dad2a`](https://github.com/jolars/diplodocus/commit/b0dad2a1b93fbf79d11ffe3ab2275508c68a89a0))
- **execution:** retain kernel port leases ([`0bad798`](https://github.com/jolars/diplodocus/commit/0bad798bbfd843925184e3ea3ead9a4bf729d402))
- preserve provenance across version updates ([`de81b6e`](https://github.com/jolars/diplodocus/commit/de81b6e1f7a308b8c1b66f76a0b2ce670dff369c)), refs [#1](https://github.com/jolars/diplodocus/issues/1) and [#5](https://github.com/jolars/diplodocus/issues/5)
- keep Git provenance observation passive ([`d228997`](https://github.com/jolars/diplodocus/commit/d228997fa1b1a34ce8b895c590e9a805f9fbcca1))
- preserve filesystem path component order ([`03c7747`](https://github.com/jolars/diplodocus/commit/03c774769960613917e73cb7d458fa81e2bb28af))
- reject YAML merges in execution metadata ([`cafd3d9`](https://github.com/jolars/diplodocus/commit/cafd3d9288007522f7a4e4c8f2e9e5f596678ad1))
- stabilize kernel startup and version tests ([`27ae246`](https://github.com/jolars/diplodocus/commit/27ae246b96dfc109f6e9cfc6d2c34d2baccaffd8))
- use published arity-parser ([`f316408`](https://github.com/jolars/diplodocus/commit/f31640846d624add67d1843d35d7c5d54f4fa14c))

All notable changes to Diplodocus will be recorded in this file by Versionary.
