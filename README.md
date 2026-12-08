# Talon Coast

An attack-helicopter game over a procedural archipelago at dusk. Fly from the cockpit, from
a chase camera or from a top-down arcade view; hunt radar stations, SAM sites, flak guns,
bunkers, warships, fighters and helicopters with the gun, rockets and guided missiles. Or
let the autopilot fly.

Built on [game-toolkit](https://github.com/sunsided/game-toolkit) (wgpu, winit) and the
[sillyecs](https://github.com/sunsided/sillyecs) archetype ECS. Every model, texture and
sound is generated at start-up: the game loads no asset files.

| | |
|---|---|
| ![Title screen](docs/screenshots/title.png) | ![Cockpit view](docs/screenshots/cockpit.png) |
| ![Chase view over the coast](docs/screenshots/chase.png) | ![A kill in the chase view](docs/screenshots/combat.png) |
| ![Top-down arcade view with map markers](docs/screenshots/top.png) | ![Looking left from the cockpit](docs/screenshots/headlook.png) |

Screenshots taken with `task shots` while the autopilot flies.

## Running

```sh
cargo run --release                         # pick a mission and fly it yourself
cargo run --release -- --autoplay           # watch the autopilot fly the campaign
cargo run --release -- --mission 2          # skip the title, fly mission 2
cargo run --release -- --view cockpit       # start in the cockpit (also: chase, top)
cargo run --release -- --help               # all options
```

| Input | Keyboard / mouse | Gamepad |
|-------|------------------|---------|
| Cyclic (pitch / roll) | W S A D | left stick |
| Pedals (yaw) | Q E, ← → | right stick X |
| Collective | R F, ↑ ↓ | right stick Y |
| Gun | Space, left mouse | right trigger |
| Rockets | X, right mouse | right bumper |
| Missile | Z, middle mouse | left bumper |
| Change view | C | Y |
| Autopilot | P | X |
| Look around (cockpit, chase) | move the mouse | |
| Top-down zoom | mouse wheel | |
| Select / launch | ↑ ↓, Enter | A |
| Back to title | Esc | |

Six missions run from a gunnery range to a strike on the whole garrison. Each sortie has
three gunships; land on the base pad to repair and rearm, and land there again to finish.

Moving the mouse turns the pilot's head in the cockpit, or swings the chase camera around
the gunship. The view holds while the mouse moves and eases back to straight ahead a
second after it stops. A locked target that is out of sight shows as an arrow on the
screen edge. The top-down view marks every enemy (objective targets in amber), rings the
gunship, and points to the nearest objective when none is on the map.

Hovering low over sand, the rotor tips throw a ring of sparks from the grit they hit (the
Kopp–Etchells effect); open ground sparks less, the city little, the sea not at all.

The game renders into a low-resolution canvas (640 × 360 by default, `--res` to change)
that is scaled up with nearest-neighbour filtering. That gives the chunky pixel look and
keeps it playable on weak or software GPUs. When the frame rate stays below 24 fps for a few seconds the game draws
trees over a shorter range, down to none. On a software renderer (llvmpipe) it runs at
about 30 fps.

### In the browser

Play it at <https://sunsided.github.io/talon-coast/>, rebuilt from `main` on every push.

The same crate builds for the web with [trunk](https://trunkrs.dev). It uses WebGPU where
the browser has it and falls back to WebGL2:

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
trunk serve --release        # http://127.0.0.1:8080, or `task web`
trunk build --release        # static files in dist/, or `task web:build`
```

Sound starts after the first key press or click (a browser rule). The command-line options
are native only.

## Development

```sh
task ci      # fmt check, clippy (pedantic, warnings are errors), docs, tests
task shots   # screenshot all three views with the autopilot flying
```

The simulation (`src/sim`) is headless and deterministic: tests fly the helicopter and run
whole engagements without a GPU. `src/render` builds procedural meshes and draws them in a
custom wgpu pass; `src/game.rs` ties input, the fixed-step clock and rendering together.
See [docs/FEATURES.md](docs/FEATURES.md) for the feature checklist.

## License

EUPL-1.2
