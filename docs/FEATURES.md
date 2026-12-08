# Feature checklist

What the game must do, and the pull request that delivers each part. Ticked items are
merged or open for review.

## Foundation (PR 1)

- [x] Cargo project on game-toolkit 0.11 and sillyecs 0.2 (`ecs.yaml` + `build.rs` codegen)
- [x] Deterministic fixed-step simulation, headless and testable
- [x] Procedural archipelago heightfield (islands, mountains, beaches, city plateau, base pad)
- [x] Custom wgpu scene pass: vertex colours, sun + sky light, distance fog, posterised dither
- [x] Sky with sun glow and banded procedural clouds; animated, sparkling translucent sea
- [x] Procedural gunship model with spinning main and tail rotors
- [x] Arcade helicopter flight model (cyclic, collective, pedals), ground contact
- [x] Three views: cockpit (instrument panel, attitude ball, HUD), chase, top-down arcade
- [x] Keyboard, mouse and gamepad input; autopilot that flies a patrol route
- [x] Screenshot harness (`--screenshot`, `--warp`, `--view`, `--autoplay`)
- [x] CI: fmt, clippy pedantic, tests, docs

## Weapons and effects (PR 2)

- [x] Gatling chin gun with tracers
- [x] Unguided rocket salvoes
- [x] Fire-and-forget guided missiles with target lock
- [x] Hits, splash damage, explosions, smoke, fire, debris, water splashes
- [x] Crash damage
- [x] Gunnery range of depots; autopilot attacks locked or nearby targets

## Enemies (PR 3)

- [ ] Radar stations that raise the alarm
- [ ] SAM launchers with guided missiles
- [ ] AAA flak guns
- [ ] Bunker complexes with machine guns
- [ ] Battleships (frigates) and patrol boats
- [ ] Enemy fighter jets and assault helicopters with AI
- [ ] Enemies shoot at the player

## Missions and autonomous play (PR 4)

- [ ] Mission definitions with objectives, briefing, success and failure
- [ ] Mission HUD: objectives, radar scope, target box, ammo
- [ ] Autopilot flies missions on its own: navigates, attacks, evades
- [ ] Title / mission select / debrief screens

## World and polish (PR 5)

- [ ] Coastal city with lit windows, roads, trees, the home helipad
- [ ] Procedural sound effects (rotor, guns, explosions) via synth
- [ ] Performance fallbacks for slow and software GPUs
