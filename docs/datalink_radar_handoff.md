# Handoff: sensor tracks, datalink and aircraft radar

## Read this first: what this project is

**Project Skies is a video game**: a sim-cade combat flight game written in Rust on the developer's own engine
(`pankarta-software`, a local clone at `../Pankarta-Software`). It is entertainment software. Real aircraft,
weapons and air defense systems (F-16-style jet, AIM-9X, NASAMS-style SAM, Sentinel-style radar) are used only as
**inspiration for gameplay**, the way most commercial flight and combat games do. Everything here is a simplified
game abstraction built from general, publicly known descriptions: point-mass missile flight, a sweeping radar beam,
an IFF yes/no, a "datalink" that is just a shared list in memory. All numbers are gameplay tuning values in `.ron`
data files, not real performance data, and none of this is meant to be, or can be, used outside the game.

The task below is ordinary game programming: making the game's AI units and the player's cockpit share
information more believably so the gameplay is more interesting (for example, flying low over the sea to stay off
enemy radar should matter).

## Working rules in this repo

- **Never launch the game, take screenshots or simulate input.** Verify with `cargo check` and `cargo test`, then
  hand off to the developer to try it in-game.
- The game builds against the engine by path. Engine changes go in `../Pankarta-Software` (push with
  `git push origin main` there), but nothing below should need engine changes.
- Code style: plain-prose doc comments explaining *why*, constants at the top of the file with a comment each,
  unit tests in the same file (`#[cfg(test)] mod tests`). Gameplay values go in data files where possible
  (`assets/weapons/.../data.ron`, read through `src/prefabs/stores/weapon.rs`).
- Positions are **floating-origin local** (`app.origin`). Any behavior that stores world positions as plain
  numbers must implement `on_origin_shift` and add `shift` to them (see `Radar` and `Missile` for examples).
  Velocities and directions are unaffected by origin shifts.
- The working tree has a lot of uncommitted work from the developer. Don't commit, reset or stash anything unless
  asked.

## Background: the bug that started this

The developer flew in from the sea toward the red base, and the SAMs fired many missiles, all in the wrong
direction (away from the player). It looked like it might be the floating origin. **It wasn't.** The causes were:

1. **The SAM launcher never turns** (`src/prefabs/ground_unit/air_defense/sam.rs`, `Behavior::update`, the block
   commented "The launcher never turns"). It stays at a fixed 30° pitch facing the truck's -Z, like a real NASAMS
   launcher set up facing a sector. The missile is ejected along that direction whatever the target's bearing.
   This is intentional and stays: the missile does the turning.
2. **The missile's seeker dropped targets past its gimbal limit.** The AIM-9X data has `gimbal_limit_deg: 90`.
   In `src/prefabs/missile/flight.rs`, `MissileFlight::advance`, a target more than 90° off the flight path was
   dropped on the first guided step, so a missile launched away from the player flew off unguided.
3. **Launch spam:** `Sam::my_shot` only waits while a team missile is still homing on the target. A missile that
   lost the target no longer counts, so the next ready SAM fired immediately, again the wrong way.

The floating origin was ruled out: radar contacts (`Radar::on_origin_shift`) and missile flight state
(`Missile::on_origin_shift`) both shift, and a shift is a translation, so it cannot reverse a direction.

## Already done (uncommitted, tests pass)

A **turnaround** phase for missiles, modelled on the AIM-9X Block II's lock-on-after-launch (LOAL) ability:

- `src/prefabs/stores/weapon.rs`, `Guidance`: two optional fields, `turnaround_time` (s) and
  `turnaround_rate_deg` (deg/s), both default 0 (no turnaround).
- `assets/weapons/missiles/aim-9x/data.ron`: `turnaround_time: 3.0`, `turnaround_rate_deg: 150.0`.
- `src/prefabs/aircraft/avionics/weapons.rs`, `gun_radar()`: the two new fields set to 0 (it builds `Guidance`
  literally).
- `src/prefabs/missile/flight.rs`:
  - `MissileFlight` has `turning_round: bool` (still allowed to turn round) and `swinging: bool` (turning now).
  - In `advance`, once guidance starts (`guidance_delay`), if the target is **past the gimbal limit**, the missile
    rotates its velocity and attitude toward the target at `turnaround_rate_deg`, at any speed (thrust vectoring),
    skipping normal proportional navigation. It stops at `TURNAROUND_DONE_DEG` (15°) off its path and homes
    normally from then on, for good. Past `turnaround_time` without getting there, it loses the target as before.
    A target already inside the gimbal when guidance starts never triggers it, so normal air-to-air shots are
    unchanged.
  - `turned_toward(from, to, max_angle)` helper (turns flat round the up axis when exactly opposite).
  - Tests: `launched_away_from_its_target_it_turns_round_and_hits`, `the_turnaround_gives_up_after_its_time`;
    `a_target_behind_it_is_lost` now sets `turnaround_time = 0`. All 33 missile tests pass
    (`cargo test --release missile`).
- Because the missile keeps its target while turning, the SAM launch spam is gone too.

**Known shortcut to fix next:** the turnaround steers at the target's *true* position every step (it reads the
`Airspace`, which is ground truth). A real LOAL missile only knows what it is told over the datalink, so sneaking
in low should be able to fool it. That's what the plan below fixes.

It applies to every AIM-9X, not only SAM launches. That's acceptable (from a jet, a locked target is inside the
90° gimbal at launch, so it practically never triggers). If the developer wants it SAM-only, make it a launch
option instead of a spec field.

## How the systems work today

### Ground radar (`src/prefabs/ground_unit/air_defense/radar.rs`)
- A real game sensor: a rotating beam (`ANTENNA_SPEED` 180°/s, so one paint about every 2 s), `BEAM_WIDTH`,
  `BEAM_HEIGHT`, detection range through a sensor collider, and a line-of-sight check (`LOS_MARGIN`).
- Per contact (`Contact`, private): the last painted position, `ContactState` (Unidentified / Identified by IFF
  after the second paint), `since_painted`, `pulses` (missed sweeps; dropped after `LOST_PULSES`).
- Public output, `Radar::tracks() -> Vec<Track>`: `id`, `position` (last paint, **not** current), `coalition`
  (IFF answer or None). Only contacts with `pulses == 0`.
- **Missing for a datalink:** velocity (only one position is kept), the track's age/time, and any way for
  something other than a SAM to read it.

### SAM (`src/prefabs/ground_unit/air_defense/sam.rs`)
- Every frame: links to its own team's live radars within `LINK_RANGE` (20 km), picks the nearest identified
  enemy from their tracks (`pick_target`), builds lock while in range (`LOCK_TIME`), and after the missile's
  `hold_to_launch` fires if `my_shot` says it's its turn.
- Fires `missile::missile(&node.id, spec, from, attitude, velocity, Some(target_id))`. The shooter is the SAM's
  node id.

### Missile (`src/prefabs/missile/`)
- `flight.rs`: plain-number flight (no scene types, fully unit tested). Seeker logic: `acquire`,
  `look_for_brighter` (IR, sun, flares), the gimbal check and proportional navigation in `advance`/`steering`.
- `behavior.rs`: the node behavior. Each frame it builds `Surroundings` from the `Airspace` node (all aircraft
  and flares this frame, ground truth) and steps the flight.
- `airspace.rs`: the `Airspace` node, published once a frame by the play scene.

### Player jet (`src/prefabs/aircraft/aircraft.rs`, `src/prefabs/aircraft/avionics/`)
- **There is no aircraft radar.** `aircraft.rs` (around lines 560-575) builds `contacts: Vec<Contact>` from every
  airborne aircraft in the scene with its exact position and velocity. No range, line of sight, sweep, IFF or
  coalition filter.
- `fire_control.rs`: the IR seeker's SPOT/SCAN, lock, next-target, helmet cue. A lock is only possible inside the
  seeker's 2.5° field around the nose or the helmet cue, within the gimbal and lock range. This is lock-on
  before launch (LOBL), which is a realistic way to fire an AIM-9X. It's LOBL-only because nothing gives a track
  for a target outside the seeker's view, except ground truth.
- `weapons.rs`, `gun_radar()`: a `Guidance` with a 60° gimbal used as the gun's lock picker. Named "radar" but it
  uses the same ground-truth contacts.

## The plan

The goal is one shared idea of a **sensor track**, several sensors producing tracks, and a **datalink per
coalition** carrying them to whoever needs them (SAMs, missiles in flight, the player's cockpit).

### Step 1: a common track type
- A public `SensorTrack` (pick the module, e.g. `src/prefabs/sensors/track.rs` or alongside the radar): target
  `id`, `position`, `velocity`, `time` (game time of the last update, or `age` in s), `coalition: Option<Coalition>`,
  `source` (sensor node id).
- Ground radar: keep the previous paint per contact and estimate velocity from two paints
  (`(p2 - p1) / dt`; zero until there are two). Expose age from `since_painted`. Shift stored positions in
  `on_origin_shift`.
- `Radar::tracks()` returns `SensorTrack`s. Update `Sam::pick_target`.
- Tests: velocity estimate from two paints, age growing between paints, origin shift.

### Step 2: the datalink
- One store per coalition, readable by anyone on that side. Simplest: a `Datalink` property on a well-known node
  (like `AIRSPACE`), rebuilt each frame from every live sensor's tracks. Fuse duplicates by target id (keep the
  freshest).
- Keep a range rule if wanted (today a SAM only links to radars within 20 km); a global per-coalition picture
  is fine for a first version. Keep the F5 link gizmos working.
- The SAM reads targets from the datalink instead of walking its own `links`.

### Step 3: datalink-cued SAM missiles (finish the LOAL)
- The missile gets a **cue**: the datalink track it was launched on, kept up to date by `Missile::update` reading
  its coalition's datalink each frame (the missile knows its shooter, so its coalition can be looked up, or pass
  the coalition at launch).
- `MissileFlight` gets something like `cue: Option<(position, velocity, age)>` set from outside each step
  (`flight.rs` stays free of scene types).
- During the turnaround, steer toward the cue's predicted position (`position + velocity * age`), **not** the
  airspace truth.
- **Track lost** (no update for a while, e.g. the radar lost the target low over the water): keep flying toward
  the last prediction, coasting.
- **Handover:** the turnaround ends, and the target becomes an IR seeker track, only when the real target is
  within the seeker's view around the direction it is looking (gimbal and `lock_range`, a field a few degrees
  wide around the cue direction) and not hidden. Otherwise it keeps flying the cue until `turnaround_time`
  runs out.
- `Sam::my_shot` must still count a cued missile as "on its way" to that target, or the launch spam comes back.
  `Missile::heat_seeker_target()` should return the cued target id during the turnaround.
- Tests in `flight.rs`: hits with a good cue; misses or loses it with a stale or wrong cue; hands over only when
  in view.

### Step 4: aircraft radar
- A radar on the jet (data-driven, like the weapons: range, scan cone azimuth/elevation, scan rate, maybe a crude
  RCS or aspect factor). Scans a cone in front of the nose, line-of-sight checks against ground and sea, produces
  `SensorTrack`s with IFF, and publishes them to its coalition's datalink. Gameplay-level modes are enough, e.g.
  a search mode and single-target track.
- Replace the ground-truth `contacts` in `aircraft.rs` with the jet's radar tracks plus datalink tracks
  (labelled by source for the HUD).
- AI aircraft can use the same radar component later.

### Step 5: fire control on tracks
- Lock a radar or datalink track; the radar slaves the IR seeker onto it (it still has to see the target with its
  2.5° field to get a LOBL lock).
- With a track but no seeker lock, allow a LOAL launch (the Step 3 cue, fed from the jet's own datalink).
- `gun_radar()` becomes the real radar's air combat modes.
- This is also the base for a radar-guided missile (an AIM-120-style weapon) later.

## Suggested order

Steps 1-3 first: small, self-contained, and they fix the "missile knows too much" shortcut on the SAMs. Step 4 is
the big one. Run `cargo check` and `cargo test --release` after each step and leave in-game testing to the
developer.
