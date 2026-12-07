# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.1](https://github.com/slaesh/librespot-server/compare/v0.4.0...v0.4.1) (2026-12-07)


### Bug Fixes

* **config:** warn on unsupported BITRATE values before falling back to 320kbps ([657f25e](https://github.com/slaesh/librespot-server/commit/657f25e6c1892f5cd7dc7c600de17934fd4dc6c1))

## [0.4.0](https://github.com/slaesh/librespot-server/compare/v0.3.1...v0.4.0) (2026-12-07)


### Features

* add opt-in audio smoothing and configurable player options ([f42edfd](https://github.com/slaesh/librespot-server/commit/f42edfd53f79ae8945aca6223b4d973760609a5a))

## [0.3.1](https://github.com/slaesh/librespot-server/compare/v0.3.0...v0.3.1) (2026-10-19)


### Bug Fixes

* **api:** cache volume when no active session and apply to spirc on connect ([2c8f1d3](https://github.com/slaesh/librespot-server/commit/2c8f1d37f3cf2f9c4bc6ca8606ae524763c6c173))

## [0.3.0](https://github.com/slaesh/librespot-server/compare/v0.2.0...v0.3.0) (2026-10-18)


### Features

* **ci:** add automated release pipeline, multi-arch builds, github pages docs, and community templates ([6c5ce25](https://github.com/slaesh/librespot-server/commit/6c5ce257f71688d1a601eb8fd3506475ce9eda90))

## [0.2.0] - 2026-10-18

### Features
- Headless Spotify Connect daemon built on `librespot` + `axum`.
- Versioned HTTP REST API (`/api/v1`) with full playback controls (`pause`, `resume`, `next`, `previous`, `volume`, `seek`, `shuffle`, `repeat`, `play-context`).
- Real-time WebSocket stream (`/api/v1/ws`) with `initial_state` snapshot, player state updates, and metadata updates.
- Optional outgoing HTTP webhooks with retry and exponential backoff.
- In-memory metadata caching for track title, artist, album, duration, context names, and CDN cover art.
- Cold-boot session recovery from `playback_state.json` and endless Spotify station radio for autoplay.
- Built-in interactive Scalar API docs (`/docs`), OpenAPI 3.1 (`/api/v1/openapi.json`), and AsyncAPI 2.6 (`/api/v1/asyncapi.json`).
- Non-crashing bit-perfect PCM FIFO sink (`44100:16:2` s16le) for Snapcast.
- Multi-stage Docker image with `cargo-chef` caching, symlink compatibility (`spotify-node`), and healthcheck.
