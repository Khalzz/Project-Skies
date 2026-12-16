/*
    The display system: what a plane's displays (its HUD, its helmet display...) show, written as data.

    - spec.rs: the types a plane's `hud.ron` is read into - displays, components, modes, conditions.
    - symbols.rs: the symbols a component can be, and the settings each takes (the list a modder reads).
    - glass.rs: a glass pane's outline, read from the model's mesh.
    - draw_hmd.rs: the same for the helmet display, from the head's view.
    - draw.rs: the components as the picture (`Symbology`) the renderer projects.
    - resolve.rs: from a display and a mode, the components to draw now, and the check of a whole file.

    This module only decides WHAT is shown. How it's put on the glass (projected to infinity, masked) is the
    renderer's, shared by every plane. The first system (see ../legacy) still draws the F-16; this one is built
    beside it and compared against it.
*/

mod draw;
mod draw_hmd;
pub mod glass;
mod resolve;
mod spec;
mod symbols;

pub use draw_hmd::{draw_hmd, HmdFrame};
pub use draw::{draw, flags_of, master_of, Frame};
pub use resolve::{Flags, Resolved};
pub use spec::{Cond, DisplaySet, DisplaySpec, Entry, Master, Mode, MountSpec, Param};
