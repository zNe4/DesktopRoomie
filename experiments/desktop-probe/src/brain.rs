//! What she chooses. The runtime knows when a choice is needed, asks for it and
//! is answered in the same call. `Brain` sees only the values it is given, never
//! the window, the clock, the presenter, the cursor or the current pose.

use crate::autonomy::QuietRoutine;

// No `Debug`, so that nothing prints what she decides by accident.
#[derive(Default)]
pub(crate) struct Brain {
    /// What she does on her own. Absent without autonomy.
    pub(crate) routine: Option<QuietRoutine>,
}
