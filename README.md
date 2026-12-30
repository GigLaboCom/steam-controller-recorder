# steam-controller-recorder

Do you have a Steam Controller, the new one (2026) or the first one (2015)? Please run this small program. It asks you
to press one control after another and writes down what the controller sends. People who do not own one can then
build support for it.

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

## 2. Do what it says

It tells you when to close Steam and when to start it. Press **S** on the keyboard to begin.

![The first screen: close Steam, connect the controller, press S](docs/1-start.png)

Then each line says what to press. The next one comes by itself, and it does not matter if you miss one.

![The recording: one line for each control, with the seconds left](docs/2-recording.png)

## 3. Send the two files

At the end it says where the files are and opens their folder:

![The end: the names of the two files and where to send them](docs/3-done.png)

| System | Where the files are |
|---|---|
| Windows | next to the program, usually in Downloads |
| macOS, Linux | in the folder `steam-controller-recorder` in your home folder |

Their names begin with `steam-controller-`. Open a [new issue](../../issues/new), sign in, drag both files into the text
field and press **Create**. No GitHub account? Send them to whoever gave you the link.

The pictures show the demo, which has a made-up controller. On macOS and Linux you can see it yourself: add ` --demo` to the
end of the line.

## If something goes wrong

| What you see | What to do |
|---|---|
| "No Steam Controller found" | Connect it by cable, or turn it on, and press S again. |
| "The controller sent nothing" | Nothing is wrong. That is a useful answer too, please send the file. |
| Linux: "the system does not let it be read" | Install the package `steam-devices` (Ubuntu, Debian: `sudo apt install steam-devices`), then disconnect the controller and connect it again. |
| macOS: "the system does not let it be read" | System Settings, Privacy & Security, Input Monitoring: allow Terminal. Close Terminal and start again. |
| The mouse moves by itself | Without Steam the controller works as a mouse and a keyboard. It ends when you put the controller down. |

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

`cargo build --release` builds it. `--list` shows what controller is found, `--demo` plays a made-up one, `check FILE`
says what a recording tells.

## What a recording says

| Question | From what |
|---|---|
| Does the controller send its state when nobody has written to it? | the number of reports with Steam closed |
| Which bit is which control? | each step has its bit in [`steps/`](steps); the table says yes or NO |
| How often do reports come, and how evenly? | the time of each report, in microseconds, taken right after it is read |
| Are any lost? | the controller's own counter |
| How much does the connection add on top of its best delivery? | the controller's own clock against the computer's (2026 only) |
| Are short presses lost? | the step "tap A as fast as you can": the number of presses and the shortest one |
| How far behind is the gamepad that Steam makes for games? | the same press in the controller's report and in Steam's gamepad (Linux: `/dev/input`; Windows: XInput, asked every millisecond) |

What it cannot say: the whole way from the finger to the screen. That takes a camera. The clock comparison shows how
uneven the delivery is, not how long the shortest one takes.

On macOS there is no comparison with the system's gamepad yet.

## The file

One JSON object on each line. The first line is about the system and the controller. Then, with `t` in microseconds:

| Line | Meaning |
|---|---|
| `{"t":0,"step":"a"}` | the step began |
| `{"t":812,"d":0,"r":"4501..."}` | a report from part `d` of the controller, whole |
| `{"t":900,"d":0,"other":"430102","length":14}` | a report of another kind: its first bytes and its length |
| `{"t":950,"twin":{...}}` | Steam's gamepad changed |
| `{"t":990,"d":0,"gone":true}` | that part went away |
| `{"t":999,"end":"done","reports":31000}` | the end: `done`, `silent` or `stopped` |

## A new version

Change the version in `Cargo.toml`, then push the tag `v` with the same number. CI builds the three programs and
puts them in a release, and the links above lead to the latest one.

## Licence

MIT.

[windows]: https://github.com/GigLaboCom/steam-controller-recorder/releases/latest/download/steam-controller-recorder-windows.exe
