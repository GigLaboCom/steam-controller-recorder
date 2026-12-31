# steam-controller-recorder

Do you have a Steam Controller, the new one (2026) or the first one (2015)? Please run this small program. It shows
one control after another, waits until you press it, and writes down what the controller sends. People who do not own
one can then build support for it.

It takes about five minutes. It only reads the controller and sends nothing anywhere. Unofficial, not made or endorsed
by Valve.

## 1. Start it

### Windows

1. Download [steam-controller-recorder-windows.exe][windows] and double-click it.
2. If Windows says "Windows protected your PC", click **More info**, then **Run anyway**. It says so because the
   program is not signed.

### macOS

1. Open **Terminal**: press ⌘ Space, type `Terminal`, press Enter.
2. Paste this line and press Enter:

```sh
mkdir -p ~/steam-controller-recorder && cd ~/steam-controller-recorder && curl -fL -o new https://github.com/GigLaboCom/steam-controller-recorder/releases/latest/download/steam-controller-recorder-macos && chmod +x new && mv new recorder && ./recorder
```

### Linux

1. Open a terminal.
2. Paste this line and press Enter:

```sh
mkdir -p ~/steam-controller-recorder && cd ~/steam-controller-recorder && u=https://github.com/GigLaboCom/steam-controller-recorder/releases/latest/download/steam-controller-recorder-linux && (curl -fL -o new $u || wget -O new $u) && chmod +x new && mv new recorder && ./recorder
```

On macOS and Linux the line makes a folder `steam-controller-recorder` in your home folder, downloads the program into
it and starts it. To start it again, paste the same line.

## 2. Do what it shows

Choose your controller: click it, or press **1** or **2** on the keyboard.

![The first screen: two controllers to choose from](docs/1-choose.png)

It tells you when to close Steam and when to start it. Then press what is lit in orange. There is no hurry, every step
waits for you. If something does not work, press **It does not work, go on**.

![The recording: the controller is drawn, and what to press is lit in orange](docs/2-recording.png)

There are two parts, without Steam and with it.

## 3. Send the two files

At the end it says where the files are, and has a button for their folder and one for the page to send them:

![The end: the names of the two files and what to do with them](docs/3-done.png)

| System | Where the files are |
|---|---|
| Windows | next to the program, usually in Downloads |
| macOS, Linux | in the folder `steam-controller-recorder` in your home folder |

Their names begin with `steam-controller-`. Open a [new issue](../../issues/new), sign in, drag both files into the text
field and press **Create**. No GitHub account? Send them to whoever gave you the link.

The pictures show the demo, which has a made-up controller. On macOS and Linux you can see it yourself: add ` --demo`
to the end of the line.

## Even better: start it from Steam

Steam makes a gamepad of its own for games, but it sends presses only to a program that Steam started. To record that
too:

1. In Steam choose **Games**, **Add a Non-Steam Game to My Library**, **Browse**, and choose this program: on Windows
   where you downloaded it, on macOS and Linux the file `recorder` in the folder `steam-controller-recorder`.
2. Find it in the library, check that its controller layout is **Gamepad**, and press **Play**.
3. Choose your controller. It begins with the second part at once. Keep its window in front.

## If something goes wrong

| What you see | What to do |
|---|---|
| "Connect the controller and turn it on" stays orange | Connect it by cable, or turn it on with the round button in the middle. |
| "Nothing comes from the controller" | If it is on, nothing is wrong. Press **It sends nothing**: that is a useful answer too, please send the file. |
| "Steam is still starting or updating" | Wait until Steam's own window opens. |
| Linux: "The system does not let the controller be read" | Install the package `steam-devices` (Ubuntu, Debian: `sudo apt install steam-devices`), then take the controller or its receiver out and put it back. |
| Linux: no window opens, or it stays black | The window needs a graphics card with a Vulkan driver: on Ubuntu and Debian it is in `mesa-vulkan-drivers`, for Nvidia in its own driver. |
| macOS: it is plugged in, but "Not connected now" stays | A MacBook asks before it lets a new USB device work: press **Allow**. If it does not ask, look at System Settings, Privacy & Security, "Allow accessories to connect", then take the controller or its receiver out and put it back. |
| macOS: "The system does not let the controller be read" | System Settings, Privacy & Security, Input Monitoring: allow Terminal. Close Terminal and start again. |
| The mouse moves by itself | Without Steam the controller works as a mouse and a keyboard. The program ignores its clicks. It ends when you put the controller down. |

## What it does and does not do

- **Only reads.** It writes nothing to the controller: no settings, no vibration, no questions about the firmware.
- **No network.** The files stay on your computer until you send them. They are plain text, so you can look inside.
- **Only Valve's controllers.** Your keyboard, your mouse and other gamepads are not recorded, with one exception: on
  Windows the buttons and axes of any gamepad that games can see are, because Steam's own gamepad looks like the others.
- **No serial numbers.** A file has the system's version, the controller's model and connection, whether Steam was
  running, the steps, and the reports about buttons and axes. Of any other report it keeps only the first three bytes
  and the length.

`cargo test` checks that the code calls nothing that writes to a device or opens a connection.

On Linux, while it records, games see the controller only through Steam.

---

# For developers

`cargo build --release` builds it. `--list` shows what controller is found and whether Steam runs, `--demo` plays a
made-up one, `check FILE` says what a recording tells.

The window is made with [GPUI](https://github.com/zed-industries/gpui). On Linux it needs a few packages to build, they
are in `LIBRARIES` in [`ci.yml`](.github/workflows/ci.yml).

## What a recording says

| Question | From what |
|---|---|
| Does the controller send its state when nobody has written to it? | the number of reports with Steam closed |
| Which bit is which control? | each step has its bit in [`steps/`](steps); the table says yes or NO |
| How often do reports come, and how evenly? | the time of each report, in microseconds, taken right after it is read |
| Are any lost? | the controller's own counter |
| How much does the connection add on top of its best delivery? | the controller's own clock against the computer's (2026 only) |
| Are short presses lost? | the step "tap A as fast as you can": the number of presses and the shortest one |
| How far behind is the gamepad that Steam makes for games? | the same press in the controller's report and in Steam's gamepad (Linux: `/dev/input`; Windows: XInput, asked every millisecond), if Steam started the program |

What it cannot say: the whole way from the finger to the screen. That takes a camera. The clock comparison shows how
uneven the delivery is, not how long the shortest one takes.

On macOS there is no comparison with the system's gamepad yet.

## The file

One JSON object on each line. The first line is about the system and the controller; `steam` there is
`closed`, `starting` or `running` (`true` or `false` in version 0.1). Then, with `t` in microseconds:

| Line | Meaning |
|---|---|
| `{"t":0,"step":"a"}` | the step began |
| `{"t":812,"d":0,"r":"4501..."}` | a report from part `d` of the controller, whole |
| `{"t":900,"d":0,"other":"430102","length":14}` | a report of another kind: its first bytes and its length |
| `{"t":950,"twin":{...}}` | Steam's gamepad changed |
| `{"t":960,"inputs":[...]}` | Linux: Valve's devices in the system's own list while the controller is read |
| `{"t":970,"skipped":"a"}` | the person went on without this control |
| `{"t":990,"d":0,"gone":true}` | that part went away |
| `{"t":999,"end":"done","reports":31000}` | the end: `done`, `silent`, `stopped` or `gone` |

## A new version

Change the version in `Cargo.toml`, then push the tag `v` with the same number. CI builds the three programs and
puts them in a release, and the links above lead to the latest one.

## Licence

MIT.

[windows]: https://github.com/GigLaboCom/steam-controller-recorder/releases/latest/download/steam-controller-recorder-windows.exe
