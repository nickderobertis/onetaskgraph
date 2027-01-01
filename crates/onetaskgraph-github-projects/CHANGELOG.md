# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.24.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.23.1...onetaskgraph-github-projects-v0.24.0) - 2027-01-01

### Added

- *(engine)* read a whole plan in one board request, and approve a design with one update ([#4275](https://github.com/nickderobertis/onetaskgraph/pull/4275))

## [0.23.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.23.0...onetaskgraph-github-projects-v0.23.1) - 2027-01-01

### Performance

- *(sources)* list documents and projects without reading the whole board, and batch cached Linear searches ([#4274](https://github.com/nickderobertis/onetaskgraph/pull/4274))

## [0.23.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.22.0...onetaskgraph-github-projects-v0.23.0) - 2027-01-01

### Added

- *(documents)* [**breaking**] title a document in a tracker from its own title template ([#4273](https://github.com/nickderobertis/onetaskgraph/pull/4273))

## [0.21.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.21.0...onetaskgraph-github-projects-v0.21.1) - 2026-12-21

### Fixed

- *(github-projects)* make the live lane's board copy fill again so the release publishes ([#4253](https://github.com/nickderobertis/onetaskgraph/pull/4253))

## [0.21.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.20.4...onetaskgraph-github-projects-v0.21.0) - 2026-12-21

### Added

- *(linear)* [**breaking**] keep a plan as one issue with its tasks and documents as sub-issues, and attach files ([#4251](https://github.com/nickderobertis/onetaskgraph/pull/4251))
- *(github-projects)* record every GitHub request the board source sends where it is sent ([#4248](https://github.com/nickderobertis/onetaskgraph/pull/4248))

## [0.20.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.20.2...onetaskgraph-github-projects-v0.20.3) - 2026-12-15

### Fixed

- preserve valid reviews across private board copies ([#4222](https://github.com/nickderobertis/onetaskgraph/pull/4222))

## [0.20.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.20.0...onetaskgraph-github-projects-v0.20.1) - 2026-12-15

### Performance

- *(attestation)* check a project's, its tasks' and its documents' attestations of several kinds in fixed reads ([#4221](https://github.com/nickderobertis/onetaskgraph/pull/4221))

## [0.20.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.19.3...onetaskgraph-github-projects-v0.20.0) - 2026-12-13

### Added

- *(attestations)* [**breaking**] version the attestation digest over canonical Markdown so a tracker's rewrites keep reviews valid ([#4211](https://github.com/nickderobertis/onetaskgraph/pull/4211))

## [0.19.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.19.2...onetaskgraph-github-projects-v0.19.3) - 2026-12-12

### Performance

- *(projection)* copy a new human task naming several repositories in one creation read ([#4209](https://github.com/nickderobertis/onetaskgraph/pull/4209))

## [0.19.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.19.1...onetaskgraph-github-projects-v0.19.2) - 2026-12-12

### Added

- *(github-projects)* [**breaking**] screen private issue links on a GitHub installation's own web host ([#4202](https://github.com/nickderobertis/onetaskgraph/pull/4202))

### Fixed

- *(projection)* copy one new human task to a board in the requests a plan copy spends on it ([#4205](https://github.com/nickderobertis/onetaskgraph/pull/4205))

## [0.18.7](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.18.6...onetaskgraph-github-projects-v0.18.7) - 2026-12-10

### Fixed

- *(copy)* write each dependency link of a board copy once, and name what a refused copy attempted ([#4188](https://github.com/nickderobertis/onetaskgraph/pull/4188))

## [0.18.6](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.18.5...onetaskgraph-github-projects-v0.18.6) - 2026-12-09

### Added

- record a hosted document's approval as one comment on it ([#4179](https://github.com/nickderobertis/onetaskgraph/pull/4179))

## [0.18.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.18.2...onetaskgraph-github-projects-v0.18.3) - 2026-12-08

### Added

- *(github-projects)* open a fresh connection after an idle pause and report each request's outcome to its caller ([#4169](https://github.com/nickderobertis/onetaskgraph/pull/4169))

## [0.18.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.18.1...onetaskgraph-github-projects-v0.18.2) - 2026-12-08

### Fixed

- *(live)* let the live GitHub Projects pair coordinate on release branches and re-runs ([#4162](https://github.com/nickderobertis/onetaskgraph/pull/4162))

## [0.18.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.18.0...onetaskgraph-github-projects-v0.18.1) - 2026-12-06

### Added

- *(copy)* ask each private source only about the addresses a public copy names ([#4151](https://github.com/nickderobertis/onetaskgraph/pull/4151))

## [0.18.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.17.6...onetaskgraph-github-projects-v0.18.0) - 2026-12-04

### Added

- *(comments)* [**breaking**] narrow listings by a projected board field and answer each commented task with its field values ([#4133](https://github.com/nickderobertis/onetaskgraph/pull/4133))
- *(sources)* [**breaking**] sweep projects and documents in sources sanitize ([#4130](https://github.com/nickderobertis/onetaskgraph/pull/4130))

## [0.17.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.17.2...onetaskgraph-github-projects-v0.17.3) - 2026-11-28

### Added

- *(github-projects)* price a batched find by the hits its caller keeps and report each read's own cost ([#4109](https://github.com/nickderobertis/onetaskgraph/pull/4109))

## [0.16.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.15.1...onetaskgraph-github-projects-v0.16.0) - 2026-11-25

### Added

- *(status)* [**breaking**] add an in-review status category every source maps, reads and writes ([#4091](https://github.com/nickderobertis/onetaskgraph/pull/4091))

## [0.15.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.15.0...onetaskgraph-github-projects-v0.15.1) - 2026-11-22

### Added

- tell the request gate when every admitted request ends, answered, failed or dropped ([#4080](https://github.com/nickderobertis/onetaskgraph/pull/4080))

## [0.15.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.14.21...onetaskgraph-github-projects-v0.15.0) - 2026-11-22

### Added

- [**breaking**] close the issue a status write leaves open, list only open board items, close duplicates, read quota ([#4077](https://github.com/nickderobertis/onetaskgraph/pull/4077))

## [0.14.15](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.14.14...onetaskgraph-github-projects-v0.14.15) - 2026-11-13

### Added

- project lists and maps onto board fields, and metadata fields onto a collapsed Linear section ([#4028](https://github.com/nickderobertis/onetaskgraph/pull/4028))

## [0.14.14](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.14.13...onetaskgraph-github-projects-v0.14.14) - 2026-11-12

### Added

- assign items to people on every plugin, opt-in per source ([#3984](https://github.com/nickderobertis/onetaskgraph/pull/3984))

## [0.14.13](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.14.12...onetaskgraph-github-projects-v0.14.13) - 2026-11-11

### Added

- add a parent relation and typed links between items ([#3982](https://github.com/nickderobertis/onetaskgraph/pull/3982))

### Fixed

- *(ci)* keep lint within its timeout and make the Windows and Linear-live flakes deterministic ([#3981](https://github.com/nickderobertis/onetaskgraph/pull/3981))

## [0.14.12](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.14.11...onetaskgraph-github-projects-v0.14.12) - 2026-11-11

### Added

- batch searches, copies, comments and held updates, and send fewer Linear and GitHub requests ([#3977](https://github.com/nickderobertis/onetaskgraph/pull/3977))
- report oversize copies before writing and screen a public copy in one batch ([#3971](https://github.com/nickderobertis/onetaskgraph/pull/3971))

## [0.14.10](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.14.9...onetaskgraph-github-projects-v0.14.10) - 2026-11-10

### Added

- hold writes to an item's version and list comments since a watermark ([#3969](https://github.com/nickderobertis/onetaskgraph/pull/3969))

## [0.14.4](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.14.3...onetaskgraph-github-projects-v0.14.4) - 2026-11-06

### Fixed

- rewrite reference-style section links on a copy to a private destination ([#3909](https://github.com/nickderobertis/onetaskgraph/pull/3909))

## [0.14.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.14.2...onetaskgraph-github-projects-v0.14.3) - 2026-11-05

### Fixed

- *(copy)* point a private document's references at records the public destination already holds ([#3900](https://github.com/nickderobertis/onetaskgraph/pull/3900))

## [0.14.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.14.1...onetaskgraph-github-projects-v0.14.2) - 2026-11-05

### Fixed

- *(test)* never reuse a board number in the run-board gate's fake account ([#3896](https://github.com/nickderobertis/onetaskgraph/pull/3896))

## [0.14.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.14.0...onetaskgraph-github-projects-v0.14.1) - 2026-11-05

### Fixed

- keep private-source section links that the copy carries as counterpart links ([#3891](https://github.com/nickderobertis/onetaskgraph/pull/3891))

## [0.14.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.13.5...onetaskgraph-github-projects-v0.14.0) - 2026-11-04

### Added

- *(boundary)* [**breaking**] rewrite declared private terms on every screened write and sweep a source on demand ([#3875](https://github.com/nickderobertis/onetaskgraph/pull/3875))

## [0.13.5](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.13.4...onetaskgraph-github-projects-v0.13.5) - 2026-11-04

### Added

- *(plugin-api)* let a task listing carry each task's first comment page ([#3881](https://github.com/nickderobertis/onetaskgraph/pull/3881))

## [0.13.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.13.2...onetaskgraph-github-projects-v0.13.3) - 2026-11-03

### Added

- *(copy)* land section links on each destination's own heading anchors ([#3868](https://github.com/nickderobertis/onetaskgraph/pull/3868))

## [0.13.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.13.0...onetaskgraph-github-projects-v0.13.1) - 2026-11-01

### Fixed

- set up GitHub project fields with the inputs GitHub accepts ([#3842](https://github.com/nickderobertis/onetaskgraph/pull/3842))

## [0.12.14](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.12.13...onetaskgraph-github-projects-v0.12.14) - 2026-10-31

### Added

- *(copy)* make a create safe to retry and guard a copy's status and priority writes ([#3838](https://github.com/nickderobertis/onetaskgraph/pull/3838))

## [0.12.13](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.12.12...onetaskgraph-github-projects-v0.12.13) - 2026-10-30

### Added

- project human tasks through existing tracker routing ([#3824](https://github.com/nickderobertis/onetaskgraph/pull/3824))

## [0.12.11](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.12.10...onetaskgraph-github-projects-v0.12.11) - 2026-10-29

### Fixed

- *(github-projects)* file a private home's public task in a private repository ([#3804](https://github.com/nickderobertis/onetaskgraph/pull/3804))

## [0.12.9](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.12.8...onetaskgraph-github-projects-v0.12.9) - 2026-10-28

### Added

- *(locate)* answer where an item lands, its counterpart and its issue's repository ([#3791](https://github.com/nickderobertis/onetaskgraph/pull/3791))

## [0.12.7](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.12.6...onetaskgraph-github-projects-v0.12.7) - 2026-10-27

### Performance

- *(copy)* batch a private source's origin lookups and reuse carried dependency edges ([#3775](https://github.com/nickderobertis/onetaskgraph/pull/3775))

## [0.12.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.12.2...onetaskgraph-github-projects-v0.12.3) - 2026-10-25

### Fixed

- *(live)* never let a finished run's board residue block the live suite ([#3761](https://github.com/nickderobertis/onetaskgraph/pull/3761))

### Performance

- *(copy)* remove redundant screening and hosted reads ([#3749](https://github.com/nickderobertis/onetaskgraph/pull/3749))

## [0.12.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.12.1...onetaskgraph-github-projects-v0.12.2) - 2026-10-25

### Performance

- *(cli)* cut store start-up and plan loading ([#3746](https://github.com/nickderobertis/onetaskgraph/pull/3746))

## [0.12.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.12.0...onetaskgraph-github-projects-v0.12.1) - 2026-10-24

### Added

- support task-owned visibility and private coordination projections ([#3725](https://github.com/nickderobertis/onetaskgraph/pull/3725))

## [0.12.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.11.1...onetaskgraph-github-projects-v0.12.0) - 2026-10-24

### Added

- [**breaking**] read dependencies from a task's own record, naming private ones opaquely ([#3724](https://github.com/nickderobertis/onetaskgraph/pull/3724))

### Performance

- cut backend requests per dependency read, status write and settlement ([#3727](https://github.com/nickderobertis/onetaskgraph/pull/3727))

## [0.9.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.9.2...onetaskgraph-github-projects-v0.9.3) - 2026-10-21

### Fixed

- *(e2e)* make the loopback board and the live journey's readiness wait reliable ([#3695](https://github.com/nickderobertis/onetaskgraph/pull/3695))

### Performance

- *(github-projects)* list a project's members and write metadata in one request each ([#3711](https://github.com/nickderobertis/onetaskgraph/pull/3711))

## [0.9.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.9.1...onetaskgraph-github-projects-v0.9.2) - 2026-10-20

### Added

- *(copy)* [**breaking**] home a plan where its repository-naming tasks route, and reuse its member project ([#3685](https://github.com/nickderobertis/onetaskgraph/pull/3685))

### Performance

- *(github-projects)* write a copied item in fewer requests ([#3692](https://github.com/nickderobertis/onetaskgraph/pull/3692))

## [0.9.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.9.0...onetaskgraph-github-projects-v0.9.1) - 2026-10-20

### Performance

- *(copy)* copy and list a plan without reading the whole board ([#3679](https://github.com/nickderobertis/onetaskgraph/pull/3679))

## [0.9.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.8.0...onetaskgraph-github-projects-v0.9.0) - 2026-10-19

### Added

- *(status)* [**breaking**] move a project item with its issue's closure and set a project's status ([#3681](https://github.com/nickderobertis/onetaskgraph/pull/3681))

## [0.8.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.7.3...onetaskgraph-github-projects-v0.8.0) - 2026-10-19

### Added

- *(status)* [**breaking**] complete landed issues and skip unrepresentable copies ([#3677](https://github.com/nickderobertis/onetaskgraph/pull/3677))

## [0.7.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.6.1...onetaskgraph-github-projects-v0.7.0) - 2026-10-14

### Added

- *(cache)* [**breaking**] cache every vouched project and document read ([#3609](https://github.com/nickderobertis/onetaskgraph/pull/3609))

## [0.6.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.6.0...onetaskgraph-github-projects-v0.6.1) - 2026-10-14

### Performance

- *(github-live)* keep the complete live lane below 300 GraphQL points ([#3604](https://github.com/nickderobertis/onetaskgraph/pull/3604))

## [0.6.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.5.0...onetaskgraph-github-projects-v0.6.0) - 2026-10-12

### Added

- *(cache)* [**breaking**] cache remote items and comments per source, served only against a token in hand ([#3595](https://github.com/nickderobertis/onetaskgraph/pull/3595))

## [0.5.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.4.0...onetaskgraph-github-projects-v0.5.0) - 2026-10-12

### Added

- *(copy)* [**breaking**] carry comments, skip items unchanged since the last copy, and copy by query ([#3593](https://github.com/nickderobertis/onetaskgraph/pull/3593))

### Fixed

- *(tests)* keep the live journey's comment-activity check to the items it wrote ([#3587](https://github.com/nickderobertis/onetaskgraph/pull/3587))

## [0.4.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.3.12...onetaskgraph-github-projects-v0.4.0) - 2026-10-10

### Added

- *(github-projects)* [**breaking**] project configured metadata onto board text fields ([#3583](https://github.com/nickderobertis/onetaskgraph/pull/3583))

## [0.3.12](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.3.11...onetaskgraph-github-projects-v0.3.12) - 2026-10-10

### Added

- classify store items and enforce private destinations ([#3580](https://github.com/nickderobertis/onetaskgraph/pull/3580))

## [0.3.11](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.3.10...onetaskgraph-github-projects-v0.3.11) - 2026-10-09

### Added

- *(cli)* print a project's task dependency graph as Mermaid ([#3576](https://github.com/nickderobertis/onetaskgraph/pull/3576))

## [0.3.9](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.3.8...onetaskgraph-github-projects-v0.3.9) - 2026-10-08

### Added

- *(github-projects)* upload image assets as GitHub user attachments ([#3560](https://github.com/nickderobertis/onetaskgraph/pull/3560))

## [0.3.4](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.3.3...onetaskgraph-github-projects-v0.3.4) - 2026-10-07

### Fixed

- *(github-projects)* select a newly commented issue in a comment-activity read ([#3442](https://github.com/nickderobertis/onetaskgraph/pull/3442))

## [0.3.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.3.2...onetaskgraph-github-projects-v0.3.3) - 2026-10-07

### Added

- *(assets)* carry image assets with tasks and documents across copies ([#3392](https://github.com/nickderobertis/onetaskgraph/pull/3392))

## [0.3.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.3.1...onetaskgraph-github-projects-v0.3.2) - 2026-10-06

### Added

- *(projects)* render a project's description from a template, with provenance and stored answers ([#3334](https://github.com/nickderobertis/onetaskgraph/pull/3334))

## [0.3.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.3.0...onetaskgraph-github-projects-v0.3.1) - 2026-10-06

### Added

- *(engine)* let a long-lived Engine end a command so sources drop what a person can change ([#3307](https://github.com/nickderobertis/onetaskgraph/pull/3307))

## [0.3.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.58...onetaskgraph-github-projects-v0.3.0) - 2026-10-06

### Added

- *(status)* [**breaking**] scope status_mapping by item kind, refuse unmapped statuses, and drop Linear's by-type fallback ([#3262](https://github.com/nickderobertis/onetaskgraph/pull/3262))

## [0.2.58](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.57...onetaskgraph-github-projects-v0.2.58) - 2026-10-03

### Performance

- *(github-projects)* search the board for project and document text ([#3231](https://github.com/nickderobertis/onetaskgraph/pull/3231))

## [0.2.55](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.54...onetaskgraph-github-projects-v0.2.55) - 2026-10-02

### Added

- *(store)* read items in batches and copy without repeating a lookup ([#3105](https://github.com/nickderobertis/onetaskgraph/pull/3105))

## [0.2.54](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.53...onetaskgraph-github-projects-v0.2.54) - 2026-10-01

### Added

- *(github-projects)* size a board search's pages to the answer it needs ([#3058](https://github.com/nickderobertis/onetaskgraph/pull/3058))

## [0.2.52](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.51...onetaskgraph-github-projects-v0.2.52) - 2026-09-29

### Added

- *(github-projects)* answer text, metadata and origin queries with GitHub's own search ([#2983](https://github.com/nickderobertis/onetaskgraph/pull/2983))
- *(copy)* record where an item was copied to and follow that link on every later copy ([#2967](https://github.com/nickderobertis/onetaskgraph/pull/2967))

## [0.2.50](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.49...onetaskgraph-github-projects-v0.2.50) - 2026-09-29

### Added

- *(query)* filter tasks by comment activity with --commented-since ([#2916](https://github.com/nickderobertis/onetaskgraph/pull/2916))

## [0.2.49](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.48...onetaskgraph-github-projects-v0.2.49) - 2026-09-28

### Fixed

- *(local-md)* update a task whose metadata holds block-scalar sequences ([#2887](https://github.com/nickderobertis/onetaskgraph/pull/2887))

## [0.2.48](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.47...onetaskgraph-github-projects-v0.2.48) - 2026-09-28

### Added

- *(task)* add a targeted task update and classify budget exhaustion ([#2805](https://github.com/nickderobertis/onetaskgraph/pull/2805))

### Fixed

- *(local-md)* keep an item's content byte for byte on write, so a copied rendering still matches its digest ([#2812](https://github.com/nickderobertis/onetaskgraph/pull/2812))

## [0.2.47](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.46...onetaskgraph-github-projects-v0.2.47) - 2026-09-27

### Added

- *(templates)* create and regenerate items from templates, keeping answers out of the body ([#2716](https://github.com/nickderobertis/onetaskgraph/pull/2716))

## [0.2.45](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.44...onetaskgraph-github-projects-v0.2.45) - 2026-09-26

### Added

- *(task)* add a first-class task priority and a field-setup verb ([#2613](https://github.com/nickderobertis/onetaskgraph/pull/2613))

## [0.2.44](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.43...onetaskgraph-github-projects-v0.2.44) - 2026-09-26

### Added

- *(task)* report the backend's short handle as a task's key ([#2585](https://github.com/nickderobertis/onetaskgraph/pull/2585))

### Fixed

- *(github-projects)* read one known item by its id, never the whole board ([#2477](https://github.com/nickderobertis/onetaskgraph/pull/2477))

## [0.2.43](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.42...onetaskgraph-github-projects-v0.2.43) - 2026-09-23

### Fixed

- *(github-projects)* converge the live journey's wait for a board item it just created ([#2415](https://github.com/nickderobertis/onetaskgraph/pull/2415))

## [0.2.40](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.39...onetaskgraph-github-projects-v0.2.40) - 2026-09-19

### Fixed

- *(github-projects)* preserve visible body bytes around the metadata slot and give sweep tests unique registrations ([#2078](https://github.com/nickderobertis/onetaskgraph/pull/2078))

## [0.2.37](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.36...onetaskgraph-github-projects-v0.2.37) - 2026-09-18

### Fixed

- *(sdk)* ship the py.typed marker in the onetaskgraph-sdk wheel ([#1891](https://github.com/nickderobertis/onetaskgraph/pull/1891))
- *(github-projects)* write issue state and Status together ([#1791](https://github.com/nickderobertis/onetaskgraph/pull/1791))

## [0.2.36](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.35...onetaskgraph-github-projects-v0.2.36) - 2026-09-17

### Added

- *(github-projects)* add missing board status options safely ([#1610](https://github.com/nickderobertis/onetaskgraph/pull/1610))

## [0.2.34](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.33...onetaskgraph-github-projects-v0.2.34) - 2026-09-16

### Added

- *(metadata)* add task, document and project metadata set verbs ([#1314](https://github.com/nickderobertis/onetaskgraph/pull/1314))

## [0.2.32](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.31...onetaskgraph-github-projects-v0.2.32) - 2026-09-15

### Added

- *(status)* add a queued category, a status-only write, and a delivers relation ([#1145](https://github.com/nickderobertis/onetaskgraph/pull/1145))

## [0.2.31](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.30...onetaskgraph-github-projects-v0.2.31) - 2026-09-14

### Added

- *(cli)* comment on a task with task comment add, list, edit and delete across every plugin ([#1073](https://github.com/nickderobertis/onetaskgraph/pull/1073))

## [0.2.30](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.29...onetaskgraph-github-projects-v0.2.30) - 2026-09-14

### Added

- *(copy)* copy only a project's named members, and report what it spent ([#904](https://github.com/nickderobertis/onetaskgraph/pull/904))

## [0.2.29](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.28...onetaskgraph-github-projects-v0.2.29) - 2026-09-14

### Fixed

- *(github-projects)* state why unknown ships disabled and never close it ([#915](https://github.com/nickderobertis/onetaskgraph/pull/915))

## [0.2.28](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.27...onetaskgraph-github-projects-v0.2.28) - 2026-09-11

### Added

- *(github-projects)* create each issue in the repository the item's own repositories field names ([#846](https://github.com/nickderobertis/onetaskgraph/pull/846))

### Fixed

- *(live)* re-check the allowance against the headers the session's own call carries ([#821](https://github.com/nickderobertis/onetaskgraph/pull/821))

## [0.2.26](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.25...onetaskgraph-github-projects-v0.2.26) - 2026-09-07

### Added

- *(github-projects)* pin what every document costs GitHub's hourly allowance, and reconcile it against GitHub ([#723](https://github.com/nickderobertis/onetaskgraph/pull/723))

## [0.2.25](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.24...onetaskgraph-github-projects-v0.2.25) - 2026-09-07

### Performance

- *(github-projects)* recover an issue whose board entry is past the first membership page, and shrink that page ([#670](https://github.com/nickderobertis/onetaskgraph/pull/670))
- *(github-projects)* stop selecting the board's built-in Labels field value ([#590](https://github.com/nickderobertis/onetaskgraph/pull/590))

## [0.2.24](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.23...onetaskgraph-github-projects-v0.2.24) - 2026-09-06

### Fixed

- *(live)* stop the startup sweep touching a run in flight, and land it past this repository's own merge path ([#538](https://github.com/nickderobertis/onetaskgraph/pull/538))

## [0.2.22](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.21...onetaskgraph-github-projects-v0.2.22) - 2026-09-04

### Added

- *(github-projects)* account for what the live tests spend, reduce it, and refuse a run the account cannot afford ([#280](https://github.com/nickderobertis/onetaskgraph/pull/280))

## [0.2.20](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.19...onetaskgraph-github-projects-v0.2.20) - 2026-09-02

### Fixed

- *(github-projects)* take the node-count calculation from the registry so the crate can be packaged ([#237](https://github.com/nickderobertis/onetaskgraph/pull/237))

## [0.2.19](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.18...onetaskgraph-github-projects-v0.2.19) - 2026-09-01

### Fixed

- *(github-projects)* read a project and its tasks without walking the board ([#235](https://github.com/nickderobertis/onetaskgraph/pull/235))

## [0.2.18](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.17...onetaskgraph-github-projects-v0.2.18) - 2026-09-01

### Fixed

- *(github-projects)* read GitHub's secondary rate limiter as one, and stop the copy outrunning it ([#173](https://github.com/nickderobertis/onetaskgraph/pull/173))

## [0.2.17](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.16...onetaskgraph-github-projects-v0.2.17) - 2026-09-01

### Added

- *(github-projects)* hold documents as design-titled issues and report their locations ([#161](https://github.com/nickderobertis/onetaskgraph/pull/161))

## [0.2.14](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.13...onetaskgraph-github-projects-v0.2.14) - 2026-09-01

### Added

- *(plugin-api)* give the source contract documents and locations ([#114](https://github.com/nickderobertis/onetaskgraph/pull/114))

## [0.2.13](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.12...onetaskgraph-github-projects-v0.2.13) - 2026-08-30

### Fixed

- make project copy atomic, publish the npm package, and provision the pre-push gate ([#87](https://github.com/nickderobertis/onetaskgraph/pull/87))

## [0.2.12](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.11...onetaskgraph-github-projects-v0.2.12) - 2026-08-29

### Fixed

- *(github-projects)* apply every predicate a query carries and declare it ([#65](https://github.com/nickderobertis/onetaskgraph/pull/65))

## [0.2.9](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.8...onetaskgraph-github-projects-v0.2.9) - 2026-08-28

### Added

- *(github-projects)* store many projects on one board as issues and their sub-issues ([#56](https://github.com/nickderobertis/onetaskgraph/pull/56))

## [0.3.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.8...onetaskgraph-github-projects-v0.3.0) - 2026-08-28

### Added

- *(github-projects)* store many projects on one board as issues and their sub-issues ([#56](https://github.com/nickderobertis/onetaskgraph/pull/56))

## [0.2.8](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.7...onetaskgraph-github-projects-v0.2.8) - 2026-08-28

### Fixed

- *(github-projects)* write the live lane only to a board it was told to use ([#51](https://github.com/nickderobertis/onetaskgraph/pull/51))

## [0.2.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.2.0...onetaskgraph-github-projects-v0.2.1) - 2026-08-26

### Added

- *(github-projects)* write tasks, projects, metadata and edges to a Projects v2 board ([#33](https://github.com/nickderobertis/onetaskgraph/pull/33))

## [0.2.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-github-projects-v0.1.0...onetaskgraph-github-projects-v0.2.0) - 2026-08-26

### Added

- *(api)* [**breaking**] carry custom metadata, repositories, and edges that leave the project ([#25](https://github.com/nickderobertis/onetaskgraph/pull/25))

## [0.1.0](https://github.com/nickderobertis/onetaskgraph/releases/tag/onetaskgraph-github-projects-v0.1.0) - 2026-08-25

### Added

- *(release)* automate versioning, publication and the proven end-user install path ([#15](https://github.com/nickderobertis/onetaskgraph/pull/15))
- *(github-projects)* draft the GitHub Projects source against its real v2 GraphQL shapes ([#14](https://github.com/nickderobertis/onetaskgraph/pull/14))
- establish the onetaskgraph workspace, its gate, its CI and its plugin contract ([#1](https://github.com/nickderobertis/onetaskgraph/pull/1))
