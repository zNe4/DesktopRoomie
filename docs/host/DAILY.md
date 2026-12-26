# Daily controls on Openbox

The [C4 acceptance record](../A01-C4-ACCEPTANCE.md) describes the exercised Openbox scope and its qualifications. The [existing Openbox guide](OPENBOX.md) covers the underlying host controls. The launcher needs a selected pair and the owner's local content.

## Using the companion

Search for **DesktopRoomie** in Rofi drun (bare Win through the existing ksuperkey → Alt+F1 route), or run `desktoproomie` in a terminal. Right-click the body for the popup. Drag to reposition. Choose Quit before editing settings or changing versions. A second launch reports an existing owner without showing or moving it.

The Openbox chain starts with **Win+V**. Release both keys, then press one letter. The owner exercised all eight leaves with both Super keys represented.

| Key | Terminal argument | Effect on success |
| --- | --- | --- |
| t | `--bring-top` | Show on its workspace and force Above |
| n | `--layer normal` | Force Normal in place |
| b | `--layer below` | Force Below in place |
| h | `--bring-here` | Move here, preserve minimization and layer, save `current` |
| r | `--recover` | Bring here, show and force Above, save `current` |
| x | `--hide` | Minimize |
| s | `--show` | Show on its workspace |
| l | `--launch` | Launch with GUI defaults |

Use `desktoproomie --layer above` to force Above without showing. A layer request preserves workspace and minimization. A WM may refuse it, particularly while minimized. Above cannot guarantee visibility over fullscreen windows. Choosing **Character** releases the forced policy without changing the observed layer. External WM changes never trigger a fight to restore policy.

Select a specific workspace from the CLI. `wmctrl -d` uses zero-based indices, so index 2 means `desktoproomie --send-to-workspace 3`. Send saves that explicit number and keeps the user on their workspace. Remote or minimized placement defers geometry and input until validated locally. Changes in workspace context, count or layout can end the request even after a move. Check the result before issuing another command. Recover is the explicit way back.

The popup includes Above, Normal, Below, available Pet and posture actions, Character, Pause/Resume movement, Hide, Dismiss and Quit. A small workarea falls back to the three layers, Dismiss and Quit if those fit, otherwise the popup is refused. Use CLI Hide when the row is absent. Pause stops automatic movement and new walks. Manual drag, safe placement, presentation and eligible stationary actions remain available. A throw while paused is an ordinary placement. A sent move can still settle. Resume starts a fresh quiet interval when the C5 routine is enabled.

With a character that declares throwing, letting go in a fast motion throws her. She turns to the side she is thrown to and flies in either movement mode with the gravity and launch strength of her own package, not the configured gravity. She stops at a side wall or the ceiling, and stays where she lands. Letting go gently or after a pause places her as usual. Press her in the air to catch her: in plane mode she stays there, in ground mode she then falls. The border to another monitor is a wall. Throwing needs monitors that fill the desktop exactly, without gaps, overlaps or mirroring, and no display change on the way: otherwise she is placed. Other characters are placed exactly as before.

With C5, a deliberate back-and-forth stroke over the visible standing character can trigger Pet. Move the pointer without pressing a button and reverse direction twice. Pet works with movement paused and requires a character who can be petted. Use the popup’s Stand action before petting a seated character. The quiet routine occasionally takes short walks near its local home or sits and later stands. Choose Sit yourself to stay seated until a deliberate change or a physical reset such as dragging. In ground mode the routine waits for landing and walks along the floor.

## Preferences

Use an absolute XDG config root or the default `~/.config/desktoproomie/settings.conf`. The [optional template](../../tools/daily/settings.conf) shows defaults. Missing settings use a 380 px square, plane movement, Balanced pacing, Forced Above and the current workspace. Pause starts off.

**Edit after Quit.** Saves rewrite the entire UTF-8 file in canonical order, replacing comments. Use one known key per line, `version=1`, and at most 8192 bytes. Keep the generated `origin` record intact or delete it. Restart for these changes.

- `canvas_size` is positive, even and at most 1024. If a valid size cannot fit the usable area or content, choose a smaller compatible size and relaunch.
- `movement_mode` is `plane` or `ground`. Ground uses the existing usable-area floor. Keep supported gravity, movement rate and walk multiplier values.
- `gravity` applies in ground mode to every character whose package does not declare its own ground gravity. For one that does, see below.
- `pace` accepts `balanced`, `power-saving` or `high-refresh`. Frame limits and mask cap must pass the launcher's joint pacing validation.
- C5 accepts `autonomy=on` or `autonomy=off`. Omitting the key enables the routine with canonical daily settings. An alternate settings file requires explicit `on`. Developer stdin and nonsemantic launches disable the routine. Invalid settings disable the routine for that launch. Turning off autonomy leaves deliberate Pet available on the semantic direct path.
- `layer_policy` accepts `force-above`, `force-normal`, `force-below` or `character`. `workspace` accepts `current` or a one-based number.

**One character's ground gravity.** A character whose package declares her own ground gravity uses that value instead of the one in `settings.conf`. To choose another, create `characters/<id>.conf` beside `settings.conf`, where `<id>` is the identifier in her package:

```
version=1
gravity=1800
```

The number is whole, from 600 to 9600, in screen pixels per second squared, and any allowed number counts. The file follows the same line rules as `settings.conf` and holds nothing else. Links are not followed. DesktopRoomie never writes it. Delete the line or the file and restart to return to her default. Gravity is visible in ground mode only and never changes how she flies when thrown.

If her fall is not what you set, look in the latest run log. `[SETTINGS] ground gravity=` shows the number and its source: `environment`, `character`, `package`, `settings` or `default`. A mistake in her file is reported there as `Ignored`, she uses her default, and saving and the quiet routine continue. If `settings.conf` holds a gravity that does not act, the log names the file where hers goes.

Startup may briefly show locally before a saved remote move. A missing workspace falls back locally without rewriting the target. Only compatible local origins are restored, clamped for an extent change. Other starts center locally. There is no exact remote-origin restore, live resize, raised floor or pack selector. C5 establishes its roaming home after initial local settlement and updates it after a confirmed drag, a confirmed landing or deliberate workspace placement settled locally. The home lives only for that run.

Confirmed user policy changes, workspace choices and settled manual placement save promptly. A landing confirmed at its exact target completes the owner's throw and counts as the placement. Catching her in the air does not. From a throw until she lands or you put her down with a drag, no position is saved, also at Quit and also if she fell, walked or was brought somewhere else in between. Otherwise Quit can save a final settled local position. Hide, Show, pause, autonomous steps, startup and unsuccessful operations do not save preferences. A partial result may leave a visible change. A lost reply does not undo owner confirmation. File errors do not undo native results. A crash can lose unsaved work.

Invalid structure uses defaults. Invalid values fall back by field or group. Either makes that launch read-only. The permanent sibling `settings.lock` protects cooperating writers only. A detected outside edit or uncertain replacement disables further saves until restart. Saves can briefly stall owner processing. Synchronous filesystem and X11 calls have no hard latency guarantee.

The GUI clears inherited preference overrides and developer stdin. Terminal launch with no arguments respects explicit direct tuning over saved values and defaults. Tuning, developer stdin or an alternate absolute `DESKTOPROOMIE_SETTINGS` path isolate that launch from writeback. Invalid explicit tuning fails. For a developer demonstration, launch with `DESKTOPROOMIE_DIRECT_STDIN=1 desktoproomie` and enter `layer normal` in Character mode. Forced policy or a busy owner rejects the request.

Terminal controls print their result. Exit 1 means local failure, 2 usage, 3 no owner, 4 duplicate, 5 busy, 6 protocol, 7 operation failed, 8 outcome unknown and 9 partial. Starting and Closing also use exit 5. No automatic resend occurs. Graphical failures use notify-send where available. Private launch and GUI action logs are in `$XDG_STATE_HOME/desktoproomie/runs` (default under `~/.local/state`). Keep space available. Each run writes directly to a file without a byte cap. Up to 20 completed logs are retained. Active logs and remnants from interrupted wrappers are excluded.

## Staging and later owner-managed installation

Only stage in a fresh private directory. Run [stage.py](../../tools/daily/stage.py) with Python 3.11+ and the absolute paths for a verified matched release. Keep the approved profile hash and content paths outside the public checkout. No compiler is needed at launch.

```sh
python3 tools/daily/stage.py --output "$stage" --home "$HOME" --version "$version" \
  --client "$client" --body "$body" --skeleton "$skeleton" --atlas "$atlas" \
  --profile "$profile" --driver "$driver" --sha256 "$approved_profile_sha256"
(cd "$stage/releases/$version" && sha256sum -c SHA256SUMS)
desktop-file-validate "$stage/desktoproomie.desktop"
xmllint --noout "$stage/openbox.xml"
```

After separate approval, Quit first. Back up the existing selector target, launcher, desktop entry, settings and Openbox configuration, recording absent files. Retain earlier releases and independent fallback launch commands. Use the same absolute XDG roots as the desktop session. For a new version, copy the whole release into a fresh directory and verify the recorded source and binary identities and local inputs before selecting. The following assumes the destination version and temporary link are unused. Stop on any error.

```sh
set -eu
umask 077
case ${XDG_DATA_HOME-} in /*) data=$XDG_DATA_HOME ;; *) data=$HOME/.local/share ;; esac
root=$data/desktoproomie
mkdir -p "$root/releases" "$HOME/.local/bin" "$data/applications"
mkdir "$root/releases/$version"
cp -p "$stage/releases/$version/"* "$root/releases/$version/"
(cd "$root/releases/$version" && sha256sum -c SHA256SUMS)
install -m 700 "$stage/desktoproomie" "$HOME/.local/bin/desktoproomie"
install -m 600 "$stage/desktoproomie.desktop" "$data/applications/desktoproomie.desktop"
ln -s "releases/$version" "$root/.next-$$"
mv -Tf "$root/.next-$$" "$root/current"
```

The launcher resolves `current` once per invocation. Keep private release inputs and referenced content unchanged. Inspect existing bindings for conflicts before adding only the staged keybind under the current Openbox keyboard element. Preserve the root menu, helpers, Win+D and Win+Space. Validate the resulting XML with `xmllint --noout` and reload with the existing Ctrl+Shift+R or `openbox --reconfigure`. Check bare Win search, both Super keys, release, timeout, Ctrl+G cancellation and unrelated typing.

To roll back, Quit, recheck the prior pair and repeat only the last two selector commands with the previous version. Restore the backed-up launcher, entry and binding fragment, validate and reload. On a first install restore prior absence and use the retained fallback. Keep the exact pre-C5 settings bytes or their prior absence with the rollback selection. With the process stopped, restore those settings when rolling back. To keep other current values, remove only the `autonomy=` line before starting C4. C4 treats that unknown key as invalid and uses read-only defaults. C5 omits the canonical default `on` when saving and preserves explicit `off`. Never overwrite a running executable.
