//! Lets a note jump movement speed stay negative, which the game clamps away.

use bs_cordl::GlobalNamespace::{
    BeatmapObjectSpawnMovementData_NoteJumpValueType, VariableMovementDataProvider,
};
use bs_cordl::UnityEngine::{Mathf, Vector3};
use quest_hook::hook;

pub fn install() {
    install!(movement_manual_update,);
}

/// The game's method, except that a negative jump speed stays negative.
#[hook("", "VariableMovementDataProvider", "ManualUpdate")]
fn movement_manual_update(this: &mut VariableMovementDataProvider, song_time: f32) {
    const MIN_SPEED: f32 = VariableMovementDataProvider::kMinNoteJumpMovementSpeed;

    let initial = this._initNoteJumpMovementSpeed;
    let Ok(relative) = this._relativeNoteJumpSpeedInterpolation.GetValue(song_time) else {
        return movement_manual_update.original(this, song_time);
    };
    let speed = initial + relative;
    // The game only has the first case.
    let target = if initial > 0.0 {
        speed.max(MIN_SPEED)
    } else {
        speed.min(-MIN_SPEED)
    };
    let Ok(unchanged) = Mathf::Approximately(this._prevNoteJumpMovementSpeed, target) else {
        return movement_manual_update.original(this, song_time);
    };

    this._targetNoteJumpMovementSpeed = target;
    this._wasUpdatedThisFrame_k__BackingField = !unchanged;
    if unchanged {
        return;
    }
    this._prevNoteJumpMovementSpeed = this._noteJumpMovementSpeed;
    this._noteJumpMovementSpeed = target;
    // With a beat offset, the jump takes longer when the notes are slower.
    if matches!(
        this._noteJumpValueType,
        BeatmapObjectSpawnMovementData_NoteJumpValueType::BeatOffset
    ) {
        let ratio = (target / initial).min(1.0);
        this._halfJumpDuration = this._initOneBeatDuration * this._halfJumpDurationInBeats / ratio;
        this._jumpDuration = this._halfJumpDuration * 2.0;
    }
    this._waitingDuration = this._spawnAheadTime - 0.5 - this._halfJumpDuration;
    this._jumpDistance = target * this._jumpDuration;
    this._halfJumpDistance = this._jumpDistance * 0.5;

    // Notes move in from far away, and then jump past the player.
    let center = &this._centerPosition;
    let forward = &this._forwardVector;
    let along = |distance: f32| Vector3 {
        x: center.x + forward.x * distance,
        y: center.y + forward.y * distance,
        z: center.z + forward.z * distance,
    };
    let half = this._halfJumpDistance;
    let start = along(100.0 + half);
    let end = along(half);
    let jump_end = along(-half);
    this._moveStartPosition = start;
    this._moveEndPosition = end;
    this._jumpEndPosition = jump_end;
}
