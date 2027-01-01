# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.24.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.23.1...v0.24.0) - 2027-01-01

### Added

- *(release)* [**breaking**] publish to npm and crates.io only, and stop publishing the Python packages ([#4278](https://github.com/nickderobertis/onetaskgraph/pull/4278))
- *(engine)* read a whole plan in one board request, and approve a design with one update ([#4275](https://github.com/nickderobertis/onetaskgraph/pull/4275))

## [0.23.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.22.0...v0.23.0) - 2027-01-01

### Added

- *(documents)* [**breaking**] title a document in a tracker from its own title template ([#4273](https://github.com/nickderobertis/onetaskgraph/pull/4273))

## [0.22.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.21.1...v0.22.0) - 2026-12-23

### Added

- *(attestations)* [**breaking**] bind reviews to their images' content, decode stored reviews one way, and reuse endpoints read ([#4257](https://github.com/nickderobertis/onetaskgraph/pull/4257))

## [0.21.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.20.4...v0.21.0) - 2026-12-21

### Added

- *(linear)* [**breaking**] keep a plan as one issue with its tasks and documents as sub-issues, and attach files ([#4251](https://github.com/nickderobertis/onetaskgraph/pull/4251))
- *(github-projects)* record every GitHub request the board source sends where it is sent ([#4248](https://github.com/nickderobertis/onetaskgraph/pull/4248))

## [0.20.4](https://github.com/nickderobertis/onetaskgraph/compare/v0.20.3...v0.20.4) - 2026-12-19

### Fixed

- *(linear)* keep document approvals where Linear accepts a new comment ([#4244](https://github.com/nickderobertis/onetaskgraph/pull/4244))

## [0.20.1](https://github.com/nickderobertis/onetaskgraph/compare/v0.20.0...v0.20.1) - 2026-12-15

### Performance

- *(attestation)* check a project's, its tasks' and its documents' attestations of several kinds in fixed reads ([#4221](https://github.com/nickderobertis/onetaskgraph/pull/4221))

## [0.20.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.19.3...v0.20.0) - 2026-12-13

### Added

- *(attestations)* [**breaking**] version the attestation digest over canonical Markdown so a tracker's rewrites keep reviews valid ([#4211](https://github.com/nickderobertis/onetaskgraph/pull/4211))

## [0.19.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.18.7...v0.19.0) - 2026-12-10

### Added

- *(assets)* [**breaking**] store, upload and copy SVG images beside PNG, JPEG, GIF and WebP ([#4196](https://github.com/nickderobertis/onetaskgraph/pull/4196))

## [0.18.6](https://github.com/nickderobertis/onetaskgraph/compare/v0.18.5...v0.18.6) - 2026-12-09

### Added

- record a hosted document's approval as one comment on it ([#4179](https://github.com/nickderobertis/onetaskgraph/pull/4179))

## [0.18.3](https://github.com/nickderobertis/onetaskgraph/compare/v0.18.2...v0.18.3) - 2026-12-08

### Added

- add conditional document approval authority verbs ([#4168](https://github.com/nickderobertis/onetaskgraph/pull/4168))

## [0.18.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.17.6...v0.18.0) - 2026-12-04

### Added

- *(comments)* [**breaking**] narrow listings by a projected board field and answer each commented task with its field values ([#4133](https://github.com/nickderobertis/onetaskgraph/pull/4133))
- *(sources)* [**breaking**] sweep projects and documents in sources sanitize ([#4130](https://github.com/nickderobertis/onetaskgraph/pull/4130))

## [0.17.6](https://github.com/nickderobertis/onetaskgraph/compare/v0.17.5...v0.17.6) - 2026-12-03

### Added

- filter documents and projects by metadata, and validate answers against a template's schema ([#4122](https://github.com/nickderobertis/onetaskgraph/pull/4122))

## [0.17.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.16.0...v0.17.0) - 2026-11-27

### Added

- *(find)* [**breaking**] stop each batched search at the hit limit it names, reading no page past it ([#4097](https://github.com/nickderobertis/onetaskgraph/pull/4097))

## [0.16.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.15.1...v0.16.0) - 2026-11-25

### Added

- *(status)* [**breaking**] add an in-review status category every source maps, reads and writes ([#4091](https://github.com/nickderobertis/onetaskgraph/pull/4091))

## [0.15.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.14.21...v0.15.0) - 2026-11-22

### Added

- [**breaking**] close the issue a status write leaves open, list only open board items, close duplicates, read quota ([#4077](https://github.com/nickderobertis/onetaskgraph/pull/4077))

## [0.14.19](https://github.com/nickderobertis/onetaskgraph/compare/v0.14.18...v0.14.19) - 2026-11-20

### Added

- *(linear)* keep item metadata in a collapsed block, and migrate legacy slots ([#4065](https://github.com/nickderobertis/onetaskgraph/pull/4065))

## [0.14.18](https://github.com/nickderobertis/onetaskgraph/compare/v0.14.17...v0.14.18) - 2026-11-19

### Added

- *(attestations)* filter project checks by status and copy status back with metadata overrides ([#4060](https://github.com/nickderobertis/onetaskgraph/pull/4060))

## [0.14.17](https://github.com/nickderobertis/onetaskgraph/compare/v0.14.16...v0.14.17) - 2026-11-19

### Added

- name each task's location in the project graph's JSON form ([#4056](https://github.com/nickderobertis/onetaskgraph/pull/4056))

## [0.14.15](https://github.com/nickderobertis/onetaskgraph/compare/v0.14.14...v0.14.15) - 2026-11-13

### Added

- project lists and maps onto board fields, and metadata fields onto a collapsed Linear section ([#4028](https://github.com/nickderobertis/onetaskgraph/pull/4028))

## [0.14.14](https://github.com/nickderobertis/onetaskgraph/compare/v0.14.13...v0.14.14) - 2026-11-12

### Added

- assign items to people on every plugin, opt-in per source ([#3984](https://github.com/nickderobertis/onetaskgraph/pull/3984))

## [0.14.13](https://github.com/nickderobertis/onetaskgraph/compare/v0.14.12...v0.14.13) - 2026-11-11

### Added

- add a parent relation and typed links between items ([#3982](https://github.com/nickderobertis/onetaskgraph/pull/3982))

## [0.14.12](https://github.com/nickderobertis/onetaskgraph/compare/v0.14.11...v0.14.12) - 2026-11-11

### Added

- batch searches, copies, comments and held updates, and send fewer Linear and GitHub requests ([#3977](https://github.com/nickderobertis/onetaskgraph/pull/3977))
- report oversize copies before writing and screen a public copy in one batch ([#3971](https://github.com/nickderobertis/onetaskgraph/pull/3971))

## [0.14.11](https://github.com/nickderobertis/onetaskgraph/compare/v0.14.10...v0.14.11) - 2026-11-10

### Added

- attest item content, validate template answers against schemas and create plan graphs from templates ([#3972](https://github.com/nickderobertis/onetaskgraph/pull/3972))

## [0.14.10](https://github.com/nickderobertis/onetaskgraph/compare/v0.14.9...v0.14.10) - 2026-11-10

### Added

- hold writes to an item's version and list comments since a watermark ([#3969](https://github.com/nickderobertis/onetaskgraph/pull/3969))

## [0.14.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.13.5...v0.14.0) - 2026-11-04

### Added

- *(boundary)* [**breaking**] rewrite declared private terms on every screened write and sweep a source on demand ([#3875](https://github.com/nickderobertis/onetaskgraph/pull/3875))

## [0.12.14](https://github.com/nickderobertis/onetaskgraph/compare/v0.12.13...v0.12.14) - 2026-10-31

### Added

- *(copy)* make a create safe to retry and guard a copy's status and priority writes ([#3838](https://github.com/nickderobertis/onetaskgraph/pull/3838))

## [0.12.13](https://github.com/nickderobertis/onetaskgraph/compare/v0.12.12...v0.12.13) - 2026-10-30

### Added

- project human tasks through existing tracker routing ([#3824](https://github.com/nickderobertis/onetaskgraph/pull/3824))

## [0.12.9](https://github.com/nickderobertis/onetaskgraph/compare/v0.12.8...v0.12.9) - 2026-10-28

### Added

- *(locate)* answer where an item lands, its counterpart and its issue's repository ([#3791](https://github.com/nickderobertis/onetaskgraph/pull/3791))

## [0.12.7](https://github.com/nickderobertis/onetaskgraph/compare/v0.12.6...v0.12.7) - 2026-10-27

### Performance

- *(copy)* batch a private source's origin lookups and reuse carried dependency edges ([#3775](https://github.com/nickderobertis/onetaskgraph/pull/3775))

## [0.12.3](https://github.com/nickderobertis/onetaskgraph/compare/v0.12.2...v0.12.3) - 2026-10-25

### Performance

- *(copy)* remove redundant screening and hosted reads ([#3749](https://github.com/nickderobertis/onetaskgraph/pull/3749))

## [0.12.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.11.1...v0.12.0) - 2026-10-24

### Added

- [**breaking**] read dependencies from a task's own record, naming private ones opaquely ([#3724](https://github.com/nickderobertis/onetaskgraph/pull/3724))

## [0.11.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.10.0...v0.11.0) - 2026-10-22

### Added

- *(copy)* [**breaking**] bind a copy to an existing destination task the caller names ([#3721](https://github.com/nickderobertis/onetaskgraph/pull/3721))
- *(copy)* [**breaking**] keep a destination item's status on update when the caller asks ([#3718](https://github.com/nickderobertis/onetaskgraph/pull/3718))

## [0.10.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.9.4...v0.10.0) - 2026-10-22

### Added

- *(copy)* [**breaking**] copy named members into an existing project without reading or writing the project ([#3714](https://github.com/nickderobertis/onetaskgraph/pull/3714))

## [0.9.4](https://github.com/nickderobertis/onetaskgraph/compare/v0.9.3...v0.9.4) - 2026-10-22

### Added

- *(engine)* read the image assets a task holds ([#3713](https://github.com/nickderobertis/onetaskgraph/pull/3713))

## [0.9.3](https://github.com/nickderobertis/onetaskgraph/compare/v0.9.2...v0.9.3) - 2026-10-21

### Performance

- *(github-projects)* list a project's members and write metadata in one request each ([#3711](https://github.com/nickderobertis/onetaskgraph/pull/3711))

## [0.9.1](https://github.com/nickderobertis/onetaskgraph/compare/v0.9.0...v0.9.1) - 2026-10-20

### Performance

- *(copy)* copy and list a plan without reading the whole board ([#3679](https://github.com/nickderobertis/onetaskgraph/pull/3679))

## [0.9.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.8.0...v0.9.0) - 2026-10-19

### Added

- *(status)* [**breaking**] move a project item with its issue's closure and set a project's status ([#3681](https://github.com/nickderobertis/onetaskgraph/pull/3681))

## [0.8.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.7.3...v0.8.0) - 2026-10-19

### Added

- *(status)* [**breaking**] complete landed issues and skip unrepresentable copies ([#3677](https://github.com/nickderobertis/onetaskgraph/pull/3677))

## [0.7.3](https://github.com/nickderobertis/onetaskgraph/compare/v0.7.2...v0.7.3) - 2026-10-18

### Fixed

- *(config)* leave a source no layer defines unconfigured instead of failing ([#3650](https://github.com/nickderobertis/onetaskgraph/pull/3650))
- *(deps)* answer a dependency read partially when a private source cannot ([#3651](https://github.com/nickderobertis/onetaskgraph/pull/3651))

## [0.7.1](https://github.com/nickderobertis/onetaskgraph/compare/v0.7.0...v0.7.1) - 2026-10-15

### Added

- *(cache)* serve Linear comments and dependency reads from the cache ([#3619](https://github.com/nickderobertis/onetaskgraph/pull/3619))

## [0.7.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.6.1...v0.7.0) - 2026-10-14

### Added

- *(cache)* [**breaking**] cache every vouched project and document read ([#3609](https://github.com/nickderobertis/onetaskgraph/pull/3609))

## [0.6.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.5.0...v0.6.0) - 2026-10-12

### Added

- *(cache)* [**breaking**] cache remote items and comments per source, served only against a token in hand ([#3595](https://github.com/nickderobertis/onetaskgraph/pull/3595))

## [0.5.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.4.0...v0.5.0) - 2026-10-12

### Added

- *(copy)* [**breaking**] carry comments, skip items unchanged since the last copy, and copy by query ([#3593](https://github.com/nickderobertis/onetaskgraph/pull/3593))

## [0.4.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.3.12...v0.4.0) - 2026-10-10

### Added

- *(github-projects)* [**breaking**] project configured metadata onto board text fields ([#3583](https://github.com/nickderobertis/onetaskgraph/pull/3583))

## [0.3.12](https://github.com/nickderobertis/onetaskgraph/compare/v0.3.11...v0.3.12) - 2026-10-10

### Added

- classify store items and enforce private destinations ([#3580](https://github.com/nickderobertis/onetaskgraph/pull/3580))

## [0.3.11](https://github.com/nickderobertis/onetaskgraph/compare/v0.3.10...v0.3.11) - 2026-10-09

### Added

- *(cli)* print a project's task dependency graph as Mermaid ([#3576](https://github.com/nickderobertis/onetaskgraph/pull/3576))

## [0.3.3](https://github.com/nickderobertis/onetaskgraph/compare/v0.3.2...v0.3.3) - 2026-10-07

### Added

- *(assets)* carry image assets with tasks and documents across copies ([#3392](https://github.com/nickderobertis/onetaskgraph/pull/3392))

## [0.3.2](https://github.com/nickderobertis/onetaskgraph/compare/v0.3.1...v0.3.2) - 2026-10-06

### Added

- *(projects)* render a project's description from a template, with provenance and stored answers ([#3334](https://github.com/nickderobertis/onetaskgraph/pull/3334))

## [0.3.1](https://github.com/nickderobertis/onetaskgraph/compare/v0.3.0...v0.3.1) - 2026-10-06

### Added

- *(engine)* let a long-lived Engine end a command so sources drop what a person can change ([#3307](https://github.com/nickderobertis/onetaskgraph/pull/3307))

## [0.3.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.58...v0.3.0) - 2026-10-06

### Added

- *(status)* [**breaking**] scope status_mapping by item kind, refuse unmapped statuses, and drop Linear's by-type fallback ([#3262](https://github.com/nickderobertis/onetaskgraph/pull/3262))

## [0.2.56](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.55...v0.2.56) - 2026-10-02

### Added

- *(linear)* bring the Linear source to parity with GitHub Projects ([#3160](https://github.com/nickderobertis/onetaskgraph/pull/3160))

## [0.2.55](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.54...v0.2.55) - 2026-10-02

### Added

- *(store)* read items in batches and copy without repeating a lookup ([#3105](https://github.com/nickderobertis/onetaskgraph/pull/3105))

## [0.2.54](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.53...v0.2.54) - 2026-10-01

### Added

- *(github-projects)* size a board search's pages to the answer it needs ([#3058](https://github.com/nickderobertis/onetaskgraph/pull/3058))

## [0.2.53](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.52...v0.2.53) - 2026-10-01

### Fixed

- *(copy)* keep a rewritten rendered document's body digest true of the copy ([#3021](https://github.com/nickderobertis/onetaskgraph/pull/3021))

## [0.2.52](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.51...v0.2.52) - 2026-09-29

### Added

- *(github-projects)* answer text, metadata and origin queries with GitHub's own search ([#2983](https://github.com/nickderobertis/onetaskgraph/pull/2983))
- *(copy)* record where an item was copied to and follow that link on every later copy ([#2967](https://github.com/nickderobertis/onetaskgraph/pull/2967))

## [0.2.50](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.49...v0.2.50) - 2026-09-29

### Added

- *(query)* filter tasks by comment activity with --commented-since ([#2916](https://github.com/nickderobertis/onetaskgraph/pull/2916))

### Fixed

- *(copy)* give a copied project's tasks ids scoped to the destination project ([#2929](https://github.com/nickderobertis/onetaskgraph/pull/2929))

## [0.2.48](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.47...v0.2.48) - 2026-09-28

### Added

- *(task)* add a targeted task update and classify budget exhaustion ([#2805](https://github.com/nickderobertis/onetaskgraph/pull/2805))

### Fixed

- *(local-md)* keep an item's content byte for byte on write, so a copied rendering still matches its digest ([#2812](https://github.com/nickderobertis/onetaskgraph/pull/2812))

## [0.2.47](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.46...v0.2.47) - 2026-09-27

### Added

- *(templates)* create and regenerate items from templates, keeping answers out of the body ([#2716](https://github.com/nickderobertis/onetaskgraph/pull/2716))

## [0.2.46](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.45...v0.2.46) - 2026-09-27

### Added

- *(templates)* render minijinja templates with declared variables and answers ([#2654](https://github.com/nickderobertis/onetaskgraph/pull/2654))

## [0.2.45](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.44...v0.2.45) - 2026-09-26

### Added

- *(task)* add a first-class task priority and a field-setup verb ([#2613](https://github.com/nickderobertis/onetaskgraph/pull/2613))

## [0.2.44](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.43...v0.2.44) - 2026-09-26

### Added

- *(task)* report the backend's short handle as a task's key ([#2585](https://github.com/nickderobertis/onetaskgraph/pull/2585))

### Fixed

- *(github-projects)* read one known item by its id, never the whole board ([#2477](https://github.com/nickderobertis/onetaskgraph/pull/2477))

## [0.2.41](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.40...v0.2.41) - 2026-09-20

### Fixed

- *(local-md)* atomic status writes, listing stable across a replacement, and a project-scoped walk ([#2128](https://github.com/nickderobertis/onetaskgraph/pull/2128))

## [0.2.40](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.39...v0.2.40) - 2026-09-19

### Fixed

- *(build)* make the network destinations optional core features and pin sibling crates exactly ([#2113](https://github.com/nickderobertis/onetaskgraph/pull/2113))

## [0.2.39](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.38...v0.2.39) - 2026-09-18

### Fixed

- *(subprocess)* hand a hosted plugin the directory of the configuration document that named it ([#2023](https://github.com/nickderobertis/onetaskgraph/pull/2023))

## [0.2.37](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.36...v0.2.37) - 2026-09-18

### Fixed

- *(github-projects)* write issue state and Status together ([#1791](https://github.com/nickderobertis/onetaskgraph/pull/1791))

## [0.2.36](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.35...v0.2.36) - 2026-09-17

### Added

- *(github-projects)* add missing board status options safely ([#1610](https://github.com/nickderobertis/onetaskgraph/pull/1610))

## [0.2.35](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.34...v0.2.35) - 2026-09-17

### Fixed

- *(local-md)* fail a listing that meets a malformed record ([#1472](https://github.com/nickderobertis/onetaskgraph/pull/1472))

## [0.2.34](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.33...v0.2.34) - 2026-09-16

### Added

- *(metadata)* add task, document and project metadata set verbs ([#1314](https://github.com/nickderobertis/onetaskgraph/pull/1314))

## [0.2.33](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.32...v0.2.33) - 2026-09-16

### Fixed

- *(local-md)* read the canonical in-progress word and resolve a file-relative root ([#1240](https://github.com/nickderobertis/onetaskgraph/pull/1240))

## [0.2.32](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.31...v0.2.32) - 2026-09-15

### Added

- *(status)* add a queued category, a status-only write, and a delivers relation ([#1145](https://github.com/nickderobertis/onetaskgraph/pull/1145))

## [0.2.31](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.30...v0.2.31) - 2026-09-14

### Added

- *(cli)* comment on a task with task comment add, list, edit and delete across every plugin ([#1073](https://github.com/nickderobertis/onetaskgraph/pull/1073))

## [0.2.30](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.29...v0.2.30) - 2026-09-14

### Added

- *(copy)* copy only a project's named members, and report what it spent ([#904](https://github.com/nickderobertis/onetaskgraph/pull/904))

## [0.2.29](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.28...v0.2.29) - 2026-09-14

### Added

- *(cli)* report a failed verb as a JSON document naming its retry class ([#903](https://github.com/nickderobertis/onetaskgraph/pull/903))

### Fixed

- *(github-projects)* state why unknown ships disabled and never close it ([#915](https://github.com/nickderobertis/onetaskgraph/pull/915))

## [0.2.27](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.26...v0.2.27) - 2026-09-07

### Added

- *(copy)* point a copied document's references at the destination's own records ([#774](https://github.com/nickderobertis/onetaskgraph/pull/774))

## [0.2.25](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.24...v0.2.25) - 2026-09-07

### Performance

- *(github-projects)* stop selecting the board's built-in Labels field value ([#590](https://github.com/nickderobertis/onetaskgraph/pull/590))

## [0.2.22](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.21...v0.2.22) - 2026-09-04

### Added

- *(github-projects)* account for what the live tests spend, reduce it, and refuse a run the account cannot afford ([#280](https://github.com/nickderobertis/onetaskgraph/pull/280))

## [0.2.21](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.20...v0.2.21) - 2026-09-02

### Fixed

- *(copy)* keep the destination's own origin when a copy comes back to it ([#252](https://github.com/nickderobertis/onetaskgraph/pull/252))

## [0.2.19](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.18...v0.2.19) - 2026-09-01

### Fixed

- *(github-projects)* read a project and its tasks without walking the board ([#235](https://github.com/nickderobertis/onetaskgraph/pull/235))

## [0.2.18](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.17...v0.2.18) - 2026-09-01

### Added

- *(linear)* hold documents as native Linear documents and report their locations ([#201](https://github.com/nickderobertis/onetaskgraph/pull/201))

### Fixed

- *(github-projects)* read GitHub's secondary rate limiter as one, and stop the copy outrunning it ([#173](https://github.com/nickderobertis/onetaskgraph/pull/173))

## [0.2.17](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.16...v0.2.17) - 2026-09-01

### Added

- *(github-projects)* hold documents as design-titled issues and report their locations ([#161](https://github.com/nickderobertis/onetaskgraph/pull/161))

## [0.2.16](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.15...v0.2.16) - 2026-09-01

### Added

- *(local-md)* hold documents in their own folder and report file locations ([#155](https://github.com/nickderobertis/onetaskgraph/pull/155))

## [0.2.15](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.14...v0.2.15) - 2026-09-01

### Added

- *(in-memory)* serve documents and both location shapes ([#138](https://github.com/nickderobertis/onetaskgraph/pull/138))
- declare the release targets this repository publishes ([#127](https://github.com/nickderobertis/onetaskgraph/pull/127))

## [0.2.14](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.13...v0.2.14) - 2026-09-01

### Added

- *(plugin-api)* give the source contract documents and locations ([#114](https://github.com/nickderobertis/onetaskgraph/pull/114))

## [0.2.13](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.12...v0.2.13) - 2026-08-30

### Fixed

- make project copy atomic, publish the npm package, and provision the pre-push gate ([#87](https://github.com/nickderobertis/onetaskgraph/pull/87))

## [0.2.12](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.11...v0.2.12) - 2026-08-29

### Fixed

- *(github-projects)* apply every predicate a query carries and declare it ([#65](https://github.com/nickderobertis/onetaskgraph/pull/65))

## [0.2.9](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.8...v0.2.9) - 2026-08-28

### Added

- *(github-projects)* store many projects on one board as issues and their sub-issues ([#56](https://github.com/nickderobertis/onetaskgraph/pull/56))
- add draft to the status vocabulary and default local-md to backlog ([#54](https://github.com/nickderobertis/onetaskgraph/pull/54))

## [0.2.1](https://github.com/nickderobertis/onetaskgraph/compare/v0.2.0...v0.2.1) - 2026-08-26

### Added

- *(github-projects)* write tasks, projects, metadata and edges to a Projects v2 board ([#33](https://github.com/nickderobertis/onetaskgraph/pull/33))

## [0.2.0](https://github.com/nickderobertis/onetaskgraph/compare/v0.1.0...v0.2.0) - 2026-08-26

### Added

- *(linear)* write tasks, projects, metadata and native dependency relations ([#31](https://github.com/nickderobertis/onetaskgraph/pull/31))
- *(copy)* add the copy verb and the plugin write seam across the engine, CLI, and both SDKs ([#29](https://github.com/nickderobertis/onetaskgraph/pull/29))
- *(api)* [**breaking**] carry custom metadata, repositories, and edges that leave the project ([#25](https://github.com/nickderobertis/onetaskgraph/pull/25))

## [0.1.0](https://github.com/nickderobertis/onetaskgraph/releases/tag/v0.1.0) - 2026-08-25

### Added

- *(release)* automate versioning, publication and the proven end-user install path ([#15](https://github.com/nickderobertis/onetaskgraph/pull/15))
- *(github-projects)* draft the GitHub Projects source against its real v2 GraphQL shapes ([#14](https://github.com/nickderobertis/onetaskgraph/pull/14))
- *(linear)* draft the Linear source against its real GraphQL shapes, without live credentials ([#10](https://github.com/nickderobertis/onetaskgraph/pull/10))
- *(npm-sdk)* generate a typed TypeScript client that drives the real binary ([#8](https://github.com/nickderobertis/onetaskgraph/pull/8))
- *(core)* implement the stdio plugin protocol so an out-of-tree plugin needs no C ABI ([#6](https://github.com/nickderobertis/onetaskgraph/pull/6))
- *(local-md)* read tasks and projects from a folder of Markdown files ([#5](https://github.com/nickderobertis/onetaskgraph/pull/5))
- *(engine)* fan queries out across sources with capability-aware pushdown and a visible plan ([#4](https://github.com/nickderobertis/onetaskgraph/pull/4))
- *(config)* layer file, environment and flag configuration over a named-source registry ([#3](https://github.com/nickderobertis/onetaskgraph/pull/3))
- establish the onetaskgraph workspace, its gate, its CI and its plugin contract ([#1](https://github.com/nickderobertis/onetaskgraph/pull/1))
