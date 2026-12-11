# Controls, Mouse & Keyboard, DualSense & Trainer Guide

---

## 1. Mouse & Keyboard (`LARP_CONTROLS=auto|mnk|pad`)

Stock `larp` only supported keyboard-as-gamepad buttons with no mouse input. Our **Enhanced Fork (v2+)** adds Raw Input (`WM_INPUT`) mouse camera look, mouse triggers, scroll-wheel cycling, PC keyboard key-cap prompts, and customizable `controls.ini` keybinds.

### Capturing & Releasing the Mouse
- In `auto`, an active physical controller takes priority. Keyboard/mouse mapping returns after the last active pad has been idle for 300 ms, or immediately when it disconnects. `mnk` keeps the configured bindings available regardless of past controller input.
- While captured, a sampled short button/trigger press remains available to the next current pad reading for up to 100 ms. This does not change key bindings, extend mouse movement or generate repeated presses.
- **Capture mouse:** Wait for startup shader compilation to finish, then **left-click inside the game window** (when no controller is active, or anytime when `LARP_CONTROLS=mnk`).
- **Release mouse:** Press **`F10`** (opens the settings overlay) or **`Alt+Tab`** out of the window.

### Default PC Keyboard & Mouse Bindings

The PC presets follow the game's **Default** controller layout. These keys send the Xbox inputs shown here. The game selects the action for the current context.

| Action | Default Key / Mouse Button | Xbox Equivalent |
|---|---|---|
| **Move / Steer** | `W` `A` `S` `D` | Left Stick |
| **Camera Look / Aim** | **Mouse Movement** *(or `I` `J` `K` `L`)* | Right Stick |
| **Shoot / Accelerate (Gas)** | **Left Mouse Button** *(or `X`)* | Right Trigger (`RT`) |
| **Aim / Brake / Reverse** | **Right Mouse Button** *(or `Z`)* | Left Trigger (`LT`) |
| **Sprint** | `Shift` | Left Stick Click (`L3`) |
| **Confirm / Accept** | `Enter` | `A` |
| **Jump / Climb / Handbrake** | `Space` | `A` |
| **Melee / Reload** | `R` | `X` |
| **Cancel / Back** | `Backspace` | `B` |
| **Interact / Enter or Exit Vehicle** | `F` / `E` | `Y` |
| **Weapon Wheel** | `Tab` / **Mouse Side Button 4** | Left Bumper (`LB`) |
| **Take Cover** | `Q` / **Mouse Side Button 5** | Right Bumper (`RB`) |
| **Cycle Weapons / D-Pad Left-Right** | **Mouse Scroll Wheel** | D-Pad Left / Right |
| **Crouch** | `Ctrl` | `B` |
| **Look Behind** | `C` / **Middle Mouse Click** | Right Stick Click (`R3`) |
| **Phone / D-Pad** | `1` `2` `3` `4` *(or Arrow Keys)* | D-Pad Up / Down / Left / Right |
| **Change Camera View** | `V` | D-Pad Down + `X` |
| **Map** | `M` | View / Select |
| **Pause** | `Esc` / `P` | Menu / Start |

### In-game shortcuts

| Shortcut | Action and availability |
|---|---|
| `F4` | Open or close Kerosene when enabled in the portable trainer edition. Other mods can define their own shortcuts. |
| `F5` / `F6` | With keyboard and mouse input enabled, `F5` temporarily forces on-foot bindings and `F6` captures or releases the mouse. |
| `F7` | Toggle first-person view in regular builds. Requires game version 1.0.2.1. |
| `F8` | Cycle vehicle camera auto-center through Auto, Off, and On when keyboard and mouse input and the camera hook are available. |
| `[` / `]` | Lower or raise look sensitivity while the mouse is captured. |
| `F9` | Cycle through the mini panel, the detailed panel, and Off. The mini panel shows base FPS, frame time, and 1% low. With XeFG, both panels show output FPS calculated from SDK reports and the last reported present count (2 includes one generated frame, 1 is a base frame, a dash means no report). The startup performance panel option opens the detailed panel. |
| `F10` | Open or close Larp Settings. On a controller, press View + Menu (Create or Share + Options on PlayStation) or LB + RB + View. |
| `Alt + Enter` | Switch between windowed and borderless fullscreen. With the launcher's display mode set to follow the game, the F10 menu reflects the change and the next launch uses that mode. An explicit startup override takes priority. |
| `Alt + F4` | Close the game window. |

In the settings menu, use the arrows or the controller's D-pad/left stick to move, Enter or A to confirm, and Esc or B to go back. Use Q/E, Page Up/Down, or LB/RB to change tabs. Tab goes to the next tab. In the new settings layout, Space or X resets the current row. F or Y asks to reset the current tab.

Diagnostic builds assign F7 to frame capture, which writes files when `LARP_CAPTURE` points to a capture folder. When `LARP_RECORD` is enabled, F8 starts or stops continuous render-pass recording.

### Controls profiles
Use **F10 → Controls → Controls profile** to select a preset. **Modern PC** is the default for new configurations and after resetting controls. The table above shows its ground layout. **Classic PC** uses `V` or `M` for the map and `Up` or `T` to open the phone. Both presets use `F` or `E` to interact and include pilot-seat keys and puzzle drag. See [controls.example.ini](controls.example.ini) for the full Modern PC layout.

Selecting either preset replaces its bindings and keeps settings such as sensitivity. Editing a key switches to **Custom**.

The four movement bindings accept comma-separated alternatives in `controls.ini`. With `move_up = W, Num8, Mouse4`, each key moves forward or accelerates with keyboard driving enabled. Mouse3, Mouse4 and Mouse5 assigned to movement stop sending their implicit stick-click or shoulder buttons. The F10 binding list shows the configured alternatives in order.

At startup, files that explicitly select Modern PC and still use the old standard ground bindings switch to the corrected layout. Custom bindings keep the Xbox buttons they already send. Preset files acquire missing compatible flight and puzzle bindings, and keys explicitly set to `none` stay unbound.

The legacy `controls.ini` names still select fixed Xbox buttons. `sprint` sends **A**, `jump` sends **X**, `reload` sends **B**, and `crouch` sends **L3**. Custom files keep their existing `map` and `view` keys. `map` sends **Menu**, and `view` (also `back` or `select`) sends **View**. `camera` is a separate binding for **D-pad Down + X**. `interact` is an extra key for **D-pad Right** alongside the regular `dpad_right` binding.

### Vehicle controls
- **Keyboard driving** (`keyboard_driving = 1` in `controls.ini`, or `LARP_KEYBOARD_DRIVING=1`) uses `W` / `S` for gas / brake in the driver's seat of a car, bike, or boat. `Shift` / `Ctrl` lean with the gameplay camera. Cinematic and other non-gameplay vehicle cameras use their configured pad buttons. In normal driving, the left mouse button sends `RB` while the radial wheel is closed. In Cinematic Camera, the left and right mouse buttons send `RT` and `LT`, respectively.
- A `Ctrl` key bound to `B` goes back or closes the phone while its panel is visible. `Backspace` also sends `B` in the default presets.
- **Handbrake and Auto Drive** (`handbrake`, Space by default): with keyboard driving enabled, the configured key sends `A` for the handbrake in normal driving. In Cinematic Camera the same key sends `B` to toggle Auto Drive.
- **No vehicle camera auto-center** (`vehicle_auto_center = 0`, or `LARP_VEHICLE_AUTO_CENTER=0`): in a vehicle the camera stays where you left it.

- **Horn / radio / headlights** (`horn = G`, `radio_wheel = Q`, `headlights = H` in the Classic PC profile) send `LS`, D-pad Left, or `B` respectively with keyboard driving enabled. While the configured weapon wheel key is held, these keys use their on-foot bindings. `Tab` + `Q` switches the wheel panel in the Classic PC profile.

- **Pilot-seat flight keys** work in the pilot's seat of planes and helicopters. Both presets use **W/S** for throttle or climb and descend, **A/D** for yaw, **Num8/Num5** for pitch down/up, **Num4/Num6** for roll, **Space** for fire and **G** for landing gear. **Num+ / Num-** also control throttle. Enable NumLock for the numpad keys. A key used for flight also takes precedence over the usual trigger and I/J/K/L camera input while piloting. You can rebind these actions in F10 or with the `flight_*` entries in `controls.ini`. Set `flight_mouse = 1` (or `LARP_FLIGHT_MOUSE=1`) to fly pitch and roll with the mouse from the pilot's seat.

Vehicle seat detection requires build 1.0.2.1. Restart after switching from an unbound flight layout if seat detection was unavailable when the game started.

### Puzzle drag (swipe / drag / turn minigames)
Mouse movement normally feeds the right stick as a *speed* (it springs back to the center about 40 ms after the mouse stops) or, with `LARP_MOUSE_CAMERA=direct`, the camera only; the move keys give the left stick eight full-length directions. Minigames that want a stick *held* at an angle, pushed part-way, or turned round smoothly are hard that way.

Hold `left_stick_drag` or `right_stick_drag` and move the mouse. **Modern PC** uses comma (`,`) and period (`.`), leaving Mouse4 and Mouse5 available for the shoulder actions. **Classic PC** uses Mouse4 and Mouse5. While held, that stick follows the mouse like a thumb on the stick, stays where you leave it while the key is held, and recenters on release. Circling the mouse turns the stick round its rim. The camera pauses while a drag key is held. `stick_drag_range` (mouse counts from center to a full stick, default 400; `LARP_STICK_DRAG_RANGE`) sets how far to move. A side button bound to a drag no longer presses `LB` / `RB` (Tab / Q still do in the Classic PC profile).

### Customizing Keybinds & Sensitivity (`controls.ini`)
`controls.ini` is **optional** (defaults work automatically without creating it). To customize bindings or sensitivity:
1. Copy [`docs/controls.example.ini`](controls.example.ini) into your main **`Larp\`** folder and rename it to **`controls.ini`** (next to `options.ini`).
2. Edit any key or sensitivity value and restart the game.

### Showing PC Key-Cap Button Prompts In-Game
With `LARP_PROMPTS=auto` (the default) key caps are chosen at start when `LARP_CONTROLS=mnk` is set or no controller is connected. To force them anyway (for example with a pad plugged in), set in `Larp\bin\launch.ps1`:
```powershell
$env:LARP_PROMPTS = 'keys'
```

---

## 2. PlayStation DualSense / DualSense Edge / DualShock 4

Enhanced `larp.exe` includes **native HID support** over **both USB and Bluetooth** — no third-party remappers needed!

1. **Close DS4Windows and Steam completely** before launching! Both tools intercept or create virtual Xbox controllers that conflict with native HID polling.
2. Connect your DualSense or DualShock 4 via USB or Bluetooth and launch `series-s.cmd` or `series-x.cmd`.
3. **PlayStation Prompts** (`Cross`, `Circle`, `Square`, `Triangle`, `L1`–`R2`, `Touchpad`) activate **automatically** when `LARP_PROMPTS=auto` detects a PlayStation controller.
4. **Adaptive Triggers** (`LARP_DS_TRIGGERS=1`) are enabled by default in `launch.ps1`.
5. **Optional Customization** (in `Larp\bin\launch.ps1`):
   - `$env:LARP_DS_LIGHTBAR = '#FF0080'` (a named color or `#RRGGBB` hex; left unset, the light bar is not overridden — there is no `'off'` value)
   - `$env:LARP_PROMPTS = 'xbox'` (if you prefer Xbox ABXY icons on a PlayStation pad)

---

## 3. Other Controllers via SDL3 (Switch Pro, 8BitDo, Generic Bluetooth/USB Pads)

Without extra files, `larp.exe` reads pads through **XInput**, which only sees Xbox controllers (and pads that pretend to be one). A Nintendo Switch Pro Controller, 8BitDo pads in Switch/Android mode, or a generic Bluetooth gamepad can work everywhere else in Windows and still do nothing in the game.

`larp.exe` can read those through **SDL3**'s gamepad API. It loads `SDL3.dll` at startup if the file is there; the package does not ship it.

1. Download the official Windows build from the [SDL releases](https://github.com/libsdl-org/SDL/releases): `SDL3-<version>-win32-x64.zip` (larp is built against SDL 3.4's headers; take a 3.4.x or newer release).
2. Extract **`SDL3.dll`** only, into **`Larp\bin\`** (next to `larp.exe`). To keep it somewhere else, set `$env:LARP_SDL_PATH` in `Larp\bin\launch.ps1` to that folder.
3. Start the game as usual. `Larp\logs\play.log` says which reader is in use:
   - without the DLL: `host pads: from XInput, which sees no DualShock 4 or DualSense: SDL3.dll not loaded from …`
   - with it, when a pad connects: `host pads: connected: <pad name>`
4. As with the DualSense, close Steam (Steam Input) and remappers such as DS4Windows / BetterJoy, so the pad isn't seen twice.

Notes:
- **Button prompts are chosen once at start.** If the pad is connected after the game has picked its prompts, `LARP_PROMPTS=auto` can show keyboard key caps. Force the style you want in `launch.ps1`: `$env:LARP_PROMPTS = 'xbox'`. Also make sure `LARP_CONTROLS` is not `mnk`.
- **Input starts once pipeline compilation reaches 100 %**, the same as for any pad.

### Nintendo Layout: Buttons by Printed Letter Instead of Position

SDL reports face buttons **by position**: the bottom button is Xbox **A**, which on a Nintendo pad is printed **B**. So when the game shows "A", you press the button labelled B (and X/Y are swapped the same way). The shoulders, triggers, `+`/`−` and stick clicks already line up (L/R = LB/RB, ZL/ZR = LT/RT, `+` = Menu, `−` = View).

To have the printed letters match the on-screen Xbox letters instead, give SDL a mapping with A↔B and X↔Y swapped. SDL reads `SDL_GAMECONTROLLERCONFIG` from the environment when it starts, and `launch.ps1` only clears `LARP_*` variables, so add this line to `Larp\bin\launch.ps1` next to the other `$env:` lines. It covers the **Nintendo Switch Pro Controller** over Bluetooth (`0500…`) and USB (`0300…`):

```powershell
$env:SDL_GAMECONTROLLERCONFIG = "0500b7e67e0500000920000000006803,Nintendo Switch Pro Controller,a:b1,b:b0,back:b4,dpdown:h0.4,dpleft:h0.8,dpright:h0.2,dpup:h0.1,guide:b5,leftshoulder:b9,leftstick:b7,lefttrigger:a4,leftx:a0,lefty:a1,rightshoulder:b10,rightstick:b8,righttrigger:a5,rightx:a2,righty:a3,start:b6,x:b3,y:b2,misc1:b11,`n0300b7e67e0500000920000000006803,Nintendo Switch Pro Controller,a:b1,b:b0,back:b4,dpdown:h0.4,dpleft:h0.8,dpright:h0.2,dpup:h0.1,guide:b5,leftshoulder:b9,leftstick:b7,lefttrigger:a4,leftx:a0,lefty:a1,rightshoulder:b10,rightstick:b8,righttrigger:a5,rightx:a2,righty:a3,start:b6,x:b3,y:b2,misc1:b11,"
```

- The mapping is SDL's own default for this pad with only `a`/`b` and `x`/`y` exchanged; `` `n `` separates the two lines.
- Other pads have their own GUID (the first field). Take that pad's default SDL mapping and swap the same four entries.
- Remove the line to go back to positional buttons. It is read only at startup.
- Updating larp replaces `launch.ps1`, so add the line again after an update.

---

## 4. Native `mods\` Loader & Trainers (WorldSmith / Z-ROX / Kerosene)

The **portable trainer edition** bundles Kerosene 0.10.1-alpha for the 1.0.2.1 story-mode build. Enable the trainer on **模组管理** and start Series S or Series X. In game, **F4** opens and closes the Simplified Chinese menu. The compact theme starts with the menu title. Arrow keys navigate, Enter selects, and Backspace goes back. Clearing the checkbox turns off the trainer the next time you launch. The launcher uses the selected save and settings directory. [Kerosene release](https://github.com/ACDevkit/Kerosene/releases/tag/v0.10.1-alpha)

The bundled Kerosene settings menu omits Show Logo Banner, Snow (the banner decoration) and Unload Kerosene. You can turn off the bundled trainer in the launcher before starting another session. [Menu patch](../tools/portable-launcher/kerosene/menu-options.patch)

Kerosene is by ACDevkit and its contributors, with ViceHook by 0x000NULL and contributors. KLVS and Z-ROX are credited for the research identified in Kerosene's notices. The trainer edition includes the upstream licences, third-party credits and data attributions under `licenses/kerosene/`.

The **模组管理** page can import individual LARP-compatible `.asi` or `.dll` modules into the user's LARP mods directory. Imported modules start disabled. Enable, disable, or remove them in the list before starting the next game session.

The portable launcher can bundle **Our Radio v0.2.0** by Salutatorian. Enable **个人电台** independently of Kerosene from **模组管理**. On **电台设置**, save a station name and choose your own music folder or use `CustomRadio` under the current data profile. Use **重新读取** to restore the saved values on that page. At the next launch, the radio scans that folder and its subfolders for MP3, FLAC, WAV, OGG, and M4A files. With the personal station tuned and the radio wheel open, use **Page Up** for the previous track, **Page Down** for the next track, and **− / +** for volume. The upstream module is an input to the local package build and stays outside Git. [Our Radio release](https://github.com/Salutatorian/our-radio/releases/tag/v0.2.0)

Enhanced `larp.exe` loads `.dll` and `.asi` mods natively at startup — no `xinput1_4.dll` proxy needed:

1. Create a **`mods`** folder inside your `Larp\` folder (`Larp\mods\`).
2. Drop your trainer `.dll` or `.asi` (e.g., `worldsmith.dll`) into `Larp\mods\`.
3. The portable launcher sets `LARP_TRAINER=1` for Z-ROX controller sharing. When Z-ROX reports that its menu is open, Larp holds back D-Pad / A / B / LB / RB from the game so those buttons navigate the Trainer. Use the installed Trainer's own keyboard shortcut to open its menu.
4. Set `$env:LARP_NO_MODS = '1'` if you want to temporarily boot with all mods disabled.
