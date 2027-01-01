# Multiplayer

Drive on the same map with friends: host a session from your own game and send them a code, or join a dedicated server.
This page is for players. To run a server that is always on, see [Dedicated server](SERVER.md).

## Ways to play together

| You want to | Do this |
|---|---|
| Play with friends, one of you hosts | The host picks **Invite friends** on the **Drive** page. The others use **Join friends** with the session code. |
| Join a server someone runs | **Servers** page: add its address, or pick it from **Public servers**. |
| Join the official server | It is in the **Servers** list as *openOMSI \| Official Server* (address `openomsi`). |
| Switch rooms without leaving the game | In the game: `Esc` → **Multiplayer...** |
| Start from a script or shortcut | `--lan-host` and `--lan-join` on the command line ([below](#command-line)). |

Windows, macOS and Linux players play together. Every player needs the same version of openOMSI: a game of another network protocol version is turned away with a message saying so.

## Friends list

The launcher's **Friends** page shows which of your friends are online and on which map. It is optional. iPhone, iPad and the App Store version for Mac do not have it yet.

1. Press **Sign in through Steam** and sign in on the Steam page that opens in your browser. OMSI 2 from a box or another shop was activated on Steam too: use that account.
2. Give your **friend code** to a friend, or type theirs and press **Send a request**.
3. To let friends join the sessions you host, turn on **Friends can join the sessions I host**. They then see **Join** beside your name.

In a session or on a server, a friend has a green icon beside their name, and is green on the Minimap and the city map; the other players are purple. Both of you need the launcher open and to be signed in.

> **Note:** Your friends recognise you in a session under any name you play with, and can find out on which public server you are. To play unrecognised, sign out on the **Friends** page first.

Friends see your name, your map and whether you can be joined, never your Steam account. Somebody who sends you a request with your code sees only your name and your badge. **New code** replaces your friend code; the old one stops working.

> **Note:** **Friends can join the sessions I host** is off until you turn it on. Like any ordinary session code, it leads all your friends to your internet address. A session in [streamer mode](#streamer-mode) does not.

A player you **block** no longer sees whether you are online, cannot reach you, and is not told. **Delete account** erases your friends list from the service at once; the hosting company's backups keep it for up to 30 days more.

The badge *Owns OMSI 2* means that Steam confirmed it. If yours is missing, start Steam with the same account and press **Check my copy**. On a phone or an ARM computer, sign in to Steam under **Setup** first.

## Host a session

The host's game runs the world for everybody: the traffic, the timetable buses, the people and the clock.

1. Open the **Drive** page and choose the map, bus and duty as usual.
2. Under **Play mode**, select **Invite friends**.
   The launcher starts preparing the internet connection in the background.
3. Optional: in **Buses of this session**, list the buses your players may drive ([see below](#limit-the-buses)).
4. Press **Host and drive**.
5. When the game has loaded, the **session code** appears on the **Drive** page and on **Running games**.
   Press **Copy code** and send it to your friends.
   In the game, `Esc` → **Copy server code** copies it too.

A session code looks like `OPENOMSI-K7M4P2`. Your friends type only what comes after `OPENOMSI-`. It has no look-alike characters, so it can be read out loud, and it ends with your game.
If the service that keeps the short codes does not answer, you get a long one instead (`OMSI-7Q4K-2M9X-HD3P-R8TZ-KC5W-NB6E`), which works the same way. For a friend whose game does not know short codes yet, the launcher has **Copy code for older versions** beside the short code.
While the host is reachable only on the local network, the page says *Getting ready for friends on the internet...*.
Once the tunnel is up it says *Friends can join from anywhere*.

> **Note:** As the host, your game receives your players' driver names, network addresses, chat and voice. You decide what you keep of it, such as logs and bans.

### Streamer mode

An ordinary session code, short or long, leads to your address, so do not show it on a stream. With **Streamer mode**
switched on before you host (in the game *Options → Interface*, in the launcher *Settings → Online*):

- Your viewers join with an even shorter code such as `OPENOMSI-K7M4`. They type only the last four characters.
- The code appears on your [stream overlay](DRIVING.md#on-your-stream), in the game's information lines
  and in the launcher once your game can be reached from the internet. It ends with your game.
- Nothing leads to your address: it is in no code and is published nowhere. Everybody comes in through the
  [tunnel](#connections-and-firewall), which can add a little delay.

A service at `tunnels.openomsi.org` keeps which session a short code stands for, and no address.
Streamer mode is for Windows, Linux and Mac only: a phone cannot open the tunnel.

### Limit the buses

**Buses of this session** takes a list separated by `;`:

- a bus folder, such as `MAN_SD200` or `Vehicles/MAN_SD200` (every bus in that folder), or
- a bus file, such as `Vehicles/MAN_SD200/MAN_SD77.bus`.

Empty means every bus. A player who drives a bus that is not on the list is sent away and told which buses the session has. They can join again with one of them.

### Running the session

Open `Esc` → **Player list...** to see who is there. As the host you can act on every player: see [Player list and moderation](#player-list-and-moderation).
`Esc` → **Administration...** sets the shared world: the clock and its speed, the weather and the AI traffic.

When the host quits, the session ends for everybody.

## Join friends

1. Get the session code from the host.
2. On the **Drive** page, press **Join friends**.
3. Paste the whole code, or type what comes after `OPENOMSI-`, and press **Confirm session**.
   The launcher checks the code and asks the host's game for the session details.
4. Choose your bus on the **Drive** page.
   The map, date, time and weather are the host's. The Drive bar shows them.
5. Press **Join and drive**.

If the code is valid but the session details cannot be read, the dialog offers **Choose a bus without session details**. The game can still connect over UDP.
If the session is full, ask the host to make room and confirm again.

To go back to driving alone, press **Cancel** in the session notice on the **Drive** page. Your previous map and bus choice come back.

## Join a server

Dedicated servers are listed on the **Servers** page. It has two tabs: **Saved servers** and **Public servers**.

### Add a server by its address

1. Open **Servers** and press **Use a server address**.
2. Type the address the server owner gave you. It can be:
   - `host` or `host:port` (UDP, port 27015 by default),
   - a web address such as `https://name.trycloudflare.com` (WebSocket),
   - `openomsi` for the official server.
3. Optional: give it a name, and pick the **Connection protocol** ([see below](#udp-or-websocket)).
4. Press **Select server** to join now, or **Save to list** to keep it for later.

Each saved server shows its icon, map, players, time, weather and message of the day. The list is asked again every 15 seconds while it is open.
**Refresh** asks one server now. The bin icon removes it from the list.

To join a saved server:

1. Press **Select server** on its card.
2. Choose your bus on the **Drive** page. Only the buses the server allows are offered.
3. Press **Join and drive**.

### UDP or WebSocket

A server can be reached two ways. The **Connection protocol** chooses:

| Protocol | When |
|---|---|
| **Auto** (default) | UDP for a plain `host:port`, WebSocket for a web address. If UDP gets no answer, the game tries the server's web port. |
| **UDP** | Fastest. Needs the server's UDP port to be reachable. |
| **WebSocket** | Goes through the server's web port or tunnel. Works where only HTTPS gets through. |

### Public servers

1. Open **Servers** → **Public servers**.
2. Press **Show the public list**.
3. Press **Select server** to join one, or the **+** button to add it to your saved servers.

Only servers whose owners chose to list themselves appear here. Your launcher checks every name, message and picture before it shows it: a flagged text is covered.

### Buses from the server

A server can offer buses you do not have installed. In the bus picker they show a notice: *Server-only bus: required files will be verified and fetched for this session when you start.*

When you press **Join and drive** with such a bus, the launcher asks **Download server vehicle**.
Matching local files are reused. Other files are checked and cached for this session. Your installed mods are never replaced.
Press **Download and join** to go on.

### Teleporting on a server

On a dedicated server, teleporting your own bus (F4 map click, the navigator's city map, a start point) is a request to the server.
Whether ordinary players may do it is the server's setting. Admins and moderators always may.

## Switch rooms in the game

`Esc` → **Multiplayer...** opens the multiplayer panel without leaving the game.

- **Join room**: paste a session code or a server address (**Paste connection code**), then **Join this room**.
  The game connects to the new room first while the current one stays open. You confirm before it switches.
- **Reconnect to current room**: join the same host again after a lost connection.
- **Leave room and play offline**: go on driving alone.

The panel warns you when the new room uses a different map (the world reloads and your drive ends) or does not allow your bus.
If you are the host, leaving or switching closes your room for all other players.

## Chat

| Key | Does |
|---|---|
| `/` | Open the chat line. If your keyboard file uses `/` for something else (OMSI 2's manual gearbox does), the chat opens on the key left of `1`, or on `\`. |
| `Enter` | Send the line. |
| `Esc` | Drop the line. |
| **V** | Show or hide the chat. |

Both keys can be changed in **Controls** (*Multiplayer: write in the chat*, *Multiplayer: show / hide the chat*).
A name cannot begin like the game's own lines in the chat (`* `, *Admin (private)*): that part is left out, or the player is called *Driver*.
Joining and leaving are announced in the chat. Insults and slurs are starred out; mild swearing is not.

### Rules of online chat

Be respectful. No insults, hate, threats, sexual content or spam, written or spoken.
The first time you play online the game shows these rules. Until you accept them you cannot write in the chat, and voice chat stays off. *Not now* closes the card; opening the chat line or pressing a talk key brings it back, while you steer with the mouse only once the bus stands. You can also read and accept them in `Esc` → **Player list...** → **Rules of online chat**.

Anyone can block or report a player who breaks them: see [Player list and moderation](#player-list-and-moderation). Contact: contact@openomsi.org.

Chat commands:

| Type | Does |
|---|---|
| `/reconnect` | Join the host again after the connection was lost, without restarting the game. |
| `/admin <password>` | Become an admin or moderator of a dedicated server. The password never goes over the network. See [Dedicated server](SERVER.md#administration). |

The chat grows with the interface size. It also has a size of its own: `Ctrl` + mouse wheel over the chat, or **Settings → General → Chat size** (50 to 300 %).
**Settings → General → Chat in online games** turns the chat off.
**Other players' names above their buses** turns the name tags on and off.

## Voice chat

Hold a key to talk: **V** for players nearby, **B** for a radio channel the whole session hears.
Voice chat is off until you switch it on in **Settings → Sound → Voice chat**.
Everything about it is in [Voice chat](VOICE.md).

> **Note:** By default **V** is both the chat's show/hide key and the nearby talk key. If you use voice chat, give one of them another key in **Controls**.

## Player list and moderation

`Esc` → **Player list...** shows every player by name and number, their ping, what they drive or do, and their role. The ping is how long their game takes to answer the host, in milliseconds. The host itself has none.
Pick a player to open their page:

- **Voice chat: audible. Mute them** / **Voice chat: muted. Hear them again** mutes that player for you only. Everybody can do this.
- **Block: no chat and no voice from them** / **Blocked. Read and hear them again** hides that player's chat lines and voice, for you only. A block is by name and is kept between sessions in `blocked_players.txt` beside `settings.cfg`. A player who changes their name is no longer blocked. To unblock somebody who is not in the session, delete their name from the file.
- **Report this player...** opens an e-mail to contact@openomsi.org in your mail program. It holds the player's name, the reason you pick, the session you joined (not in streamer mode), the game's version and that player's last chat lines. You read it, complete it and send it yourself. Somebody who has left the session is no longer in the list: write to the same address with their name.

The host of a session, and an admin or moderator of a server, also get:

| Action | Does |
|---|---|
| **go to** | Puts your bus beside theirs. |
| **bring here** | Puts their bus beside yours. |
| **repair and refuel their bus** | Repairs and refuels it. |
| **put their bus back on its wheels** | Rights a bus that tipped over or got stuck. |
| **Silence their voice chat for everybody** / **Allow their voice chat again** | Mutes them for the whole session. |
| **Send away...** | Kicks them, with an optional reason. They can join again. |
| **Ban this machine...** | Bans their computer: this session or all your sessions, for a day, a week or for good. Or **Only for this run** (by name and address). |

**Banned machines** at the end of the list shows the bans and lifts them.
A ban holds the machine, not the name: changing a name does not lift it. How machine bans work is in [Dedicated server](SERVER.md#bans).

The reasons offered are: none, *Reckless driving or blocking others*, *Insulting or spamming in the chat*, *Cheating or exploiting the game*, *Against the server's rules*.

## What is shared

The host (or the server) owns the world. Each player owns their own bus.

| Shared from the host | Your own |
|---|---|
| Map, date, time of day, weather, season | Your bus and how you drive it |
| AI traffic, timetable buses, traffic lights | Your money |
| People on the pavements and at the stops | The timetable of your own duty |
| The clock and its speed | Your settings, graphics and sound |

How it works in play:

- **One world.** A joining game simulates no traffic and no people. It draws the host's world 160 ms in the past (up to 450 ms on an uneven connection), so it moves smoothly between the host's updates.
- **Passengers.** When your bus stands at a stop with a door open, your game asks the host for the people waiting there. On a dedicated server they are yours from 50 km/h and 55 m before the stop, to get up and signal; whoever does not get in goes back to the server. Nobody is ever on two buses.
  Everybody sees the passengers in everybody's bus.
- **Timetable tours.** The host's timetable leaves the tour you drive to you. Its AI bus comes back from the next departure when you leave.
- **Other players' buses** are drawn and heard where they stand, and the AI traffic treats them as obstacles.
  Their doors, wipers, needles, displays, script sounds and script variables follow their owner's game.
- **A bus you do not have.** You see another bus in its place, as a rule the one you drive yourself, and a message says who drives what when you meet that player ([see below](#other-players-buses)).

A player on foot can ride in another player's bus. To ask for a door, stand within 3.2 m of an entry point outside a bus (or an exit point inside the bus you ride) and press `Ctrl+Alt+S`. The request goes to the bus's owner, or to the host for an AI bus. The key is **Passenger: request entry / exit** in **Controls**.

### Encryption

Positions, chat and voice are encrypted between each player and the host, whichever way the connection goes: the data with ChaCha20-Poly1305, after an X25519 agreement that the host signs with Ed25519. The host can read them: its game runs the session. [The relay's page](RELAY.md#how-a-session-is-encrypted) says how it works and where its limits are.

A game without this encryption cannot join, and is told to update.

### The host's mods

**A game you host sends no files.** Every player installs the map and what it uses (objects, splines, vehicles) before joining; the HUD says which map is missing. What a player lacks is not drawn in their game.

A dedicated server passes its map and what the map uses on only when its owner sets [`share_maps = 1`](SERVER.md#sharing-the-map). A joining game then downloads what it lacks before it loads the map, checks each file against a SHA-256 hash, and keeps it for next time.

A green box drives in the place of an AI vehicle that you do not have, of its kind's size, so nobody runs into a car they cannot see. (A grey box is a player.)

The downloads travel encrypted and are stored sealed in `~/.openomsi/lan-store`. They are meant for playing the session, not for keeping. Copying them out of the game's folders gives unreadable files.
This is obfuscation, not a lock: the decryption runs on your own computer.

To see how much space multiplayer downloads take, or to clear them, open **Troubleshooting** → **Disk cache and multiplayer downloads**.

### Plugins a server suggests

A server can suggest plugins of the openOMSI plugin catalog. When you select it in the launcher, the launcher shows those you do not have, as the catalog describes them, and you may install them or go on without. They come from the catalog, never from the server, and run in the sandbox; a server can never give a plugin full access to your computer. See [Suggested plugins](SERVER.md#suggested-plugins).

### Other players' buses

- If you have the same bus installed, you see your own copy, whatever its version.
  Its doors, lights, displays and script variables follow its driver's game, with or without mod sharing: sharing only decides whether a bus you lack may be downloaded.
- If not, you see another bus in its place, as a rule the one you drive yourself. The first time that player comes near, a message names them and their bus, so that you can install it.
- On a dedicated server that passes mods on, you get the bus itself for the session, when you, its player and its author allow it and an admin approved it ([Sharing and paid content](#sharing-and-paid-content)). Otherwise buses stay with their players.
- A dedicated server can still offer the buses of its own list ([Buses from the server](#buses-from-the-server)).

### Collisions between players

Players' buses pass through each other unless both players turn on *Settings → Interface →
Collisions with other players* (in the launcher: *General → Online*). It is off at first. Two
players who both have it on can crash into each other: both buses take the damage and the push of
any other collision. Only the driver who ran into the other loses points for it, in the personnel
file and the trip's report; two that meet head on both do. The bus that was run into is damaged more
than the one that ran into it; two that meet head on are damaged alike. Players who leave it off are
never hit.

- **Nobody can hit you at first**: for 10 seconds after you appear, are moved to another place,
  come back from a pause or turn the setting on, the others pass through you. The game tells you
  when it ends.
- Two buses that stand inside each other after that, or after a bad connection, pass through each
  other until they are clear.
- A bus that stands is not pushed along by one that leans on it: only a crash moves it.
- The rear section of an articulated bus counts as well: it runs into the others, and a blow on it
  dents that section and turns it about its joint.
- The dents and broken glass show in the games of the two players in the crash, not yet in the
  others'. They go when their driver has the bus repaired.
- The two players need a version with this setting. The server or host may be older.

## Sharing and paid content

For players and for the authors and publishers of add-ons.

**Off until you turn it on.** No mod leaves your computer and none is downloaded before you have read and accepted the terms: launcher, *Settings > General > Online > Share mods with other players*. This holds for everybody, also with settings of an earlier version. If the terms change, you are asked again. A dedicated server has `mod_sharing` for it ([Server](SERVER.md#passing-mods-on)). While it is off, players see another bus in place of one they do not have.

There is one exception: a server's own bus that you choose to drive yourself. The launcher asks **Download server vehicle** for it, and your **Download and join** counts for that bus alone. The buses of the other players, the server's own among them, still need the terms.

**What is shared.** Only mods whose author allows it, with the file described below. Being free to download is no permission. With sharing on, that is:

- on a dedicated server, your bus to the players who lack it, and theirs to you, each once an admin of that server has approved it;
- a dedicated server's own buses that their authors allow, and its map with `share_maps = 1`;
- the depot files (`.hof`) a dedicated server's AI buses use, so that you see its destination signs. You keep them in memory only.

**A game a player hosts shares nothing.** It takes no mod in and passes none on, and there is no option for it. Only dedicated servers do.

What goes is encrypted on the way, sealed on the disk, and never written into anybody's `Vehicles` or `maps` folder.

**Who can read the files.** The server's key is on the server machine and openOMSI is open source: whoever runs the server can read what its players send.

**What is never shared,** whatever that file says. A folder is kept back as a whole when:

- one of its models is a protected OMSI 2 mesh (`.o3d` version 7 with the protection flags), the form payware ships in;
- it holds a file of a paid add-on (DLC) from Steam. The game knows them from Steam's own notes on that computer, or from its own download from Steam, by the file's path, and a model also by its content, so a renamed copy is found too. When a DLC is installed but its files are not known, nothing of that OMSI 2 folder is shared. The same holds for an OMSI 2 without Steam (a copy, the box edition, most servers): nothing there tells a DLC from the rest. Mods in a content folder of their own are not affected;
- it is a vehicle, map, object or spline pack of OMSI 2 itself. The game knows them from the same notes, by their folder; the two original maps and the MAN buses are known everywhere, also on a server without Steam. A mod that has such a folder's files in it, copied under another name, is not found out;
- its author put a marker file named `openomsi-noshare.txt` (or `noshare`, `noshare.txt`) in its folder;
- it comes from an openOMSI publisher pack that is protected, or that says it may not be passed on.

**Before you join.** When you choose a session, the launcher shows its mods: the players' buses, the map, the map's objects and splines, and its AI traffic. For each one you lack it says what happens: another bus or a green box is shown, you install it yourself (with a link to its page, where the author gave one), or it is downloaded for this session. Nothing is downloaded unless you choose it there. Sessions of earlier versions have no such list, and nothing is downloaded from them.

**For authors: allowing it.** Put a text file named `openomsi-share.txt` in the folder of the vehicle, map, object or spline:

```text
share  = yes
author = Jane Doe
link   = https://example.org/my-bus
also   = Fonts/MyBus.oft
also   = Sounds/MyBus/
```

- `share = yes` allows it. Without the file, or with anything else, the mod is not passed on.
- `author` and `link` are optional. Players who lack the mod see them, also when `share` is `no`.
- `also` names what the mod keeps outside its folder, a file or a folder ending in `/`. It cannot speak for another vehicle, map, object or spline: each needs its own author's file.
- A signed publisher pack that allows sharing needs no such file where the pack is installed. A server that takes your bus must have the pack too: without it, it cannot tell that the bus is from the pack, and refuses it. Put the file in as well to do without.
- A depot file in the shared `HOFs` folder goes with `also = HOFs/MyTown.hof` of the bus that uses it.

**For players and hosts.** You answer for what leaves your computer or server. Never add the file to a mod that is not yours.

**Its limits.** The file is its author's statement, not a lock: the game cannot tell who wrote it. Only protected models, OMSI 2's own content, Steam's paid add-ons and signed packs are a technical barrier, and Steam's add-ons only on a computer that has them: a server without them cannot recognise them. A modified client can save what it is given to render.

## Connections and firewall

A short code leads to the addresses the host has published (step 2 below). A long one carries up to three itself: a VPN address first (Hamachi `25.x.x.x`, Radmin VPN `26.x.x.x`, ZeroTier, Tailscale `100.64.0.0/10`), then the LAN address.
The joining game tries all of them at once and keeps the one that answers.
In [streamer mode](#streamer-mode) there are none, steps 1 and 2 below are left out on both sides, and only the tunnel is used.

Over the internet, no VPN and no port forwarding is needed:

1. The host asks its router to forward the port (UPnP).
2. Both games learn their public address (STUN) and meet through a public message relay that passes only the addresses (UDP hole punching).
3. If that fails, the joining game uses the host's free Cloudflare quick tunnel. The game downloads `cloudflared` itself the first time it hosts. If the quick tunnel does not answer within about a minute, the host gets a backup address (`https://p-….openomsi.net`) instead.
   With the environment variable `OMSI_RELAY=relay.openomsi.net:27000` the host uses openOMSI's own relay first, which carries the game's UDP datagrams, and Cloudflare only when the relay does not answer. This is a test for now. A dedicated server has [a key for it](SERVER.md#relay) in its `server.cfg`. [What the relay does with your data](RELAY.md).

If nothing answers within 10 seconds, the joining game gives up and says why that may be.

| Port | Protocol | Used for |
|---|---|---|
| 27015 | UDP | The session. A host on a busy machine takes the next free port up to 27024. |
| 27015 | TCP | The files a dedicated server shares. |
| 27025 | TCP | A dedicated server's web port (status, WebSocket players). |

The host's firewall must let the game receive UDP on its port. On Windows, allow it for public networks too: Windows treats a Hamachi network as public.

## Command line

| Flag | Does |
|---|---|
| `--lan-host <port>` | Host a session on this UDP port. `0` takes 27015, or the next free port up to 27024. |
| `--lan-join <where>` | Join a session. `<where>` is a session code, a short code (`OPENOMSI-K7M4P2`), `ip`, `ip:port`, a host name, a bare port (a host on this machine), a web address (`https://…`, WebSocket), `openomsi` (the official server) or `auto` (search the local network). |
| `--lan-name <name>` | Your name as the others see it. The launcher passes your profile name. |
| `--session-buses "<bus>;<bus>"` | The buses a session you host allows ([as above](#limit-the-buses)). |

The full list of flags is in [Command line](COMMAND_LINE.md).

## Common problems

**"no answer from … within 10 s"**
- Check that the session still runs and that the whole code was copied.
- The host's firewall must allow UDP 27015-27024. On Windows, allow it for public networks too.
- Some mobile and carrier networks change the port for every connection. Two such networks cannot be connected directly. The host can forward UDP 27015 on the router, both players can use a VPN, or you can play on a dedicated server.

**"Host's mods could not be downloaded" (a dedicated server that shares its map or buses)**
- A joining game reaches the server's mods on TCP 27015, the same number as the session's UDP port. A router that forwards only UDP lets the game in, but not the mods: the host forwards TCP 27015 as well (or the port the host's game says it uses).
- Without that, the mods go through the host's tunnel or a dedicated server's web port. A tunnel whose host side is gone is passed over, and the log says so (`LAN mods: the host's tunnel … does not answer`).
- AI vehicles that are not installed on the joining game are left out of its world: install them with the map.

**"both players need the same version"**
The host and the joining game have different network protocol versions. Update both to the same openOMSI version.

**"the session is full"**
The host or server has reached its player limit.

**"you are banned from this session"**
The host or a server admin banned your machine. Only they can lift it.

**"this session needs the game's identifier for bans"**
The server turns away players who send no machine identifier. Turn on **Settings → General → Send servers an identifier for bans**.

**"only these buses can be driven here (…)"**
The session has a bus list. Join again with one of the buses named.

**The map is missing**
The HUD names the map. Install it, or ask the server owner whether the server shares its map.

**"the host has not answered for … s - the session is over"**
The connection was lost. Type `/reconnect` in the chat, or use `Esc` → **Multiplayer...** → **Reconnect to current room**.

**The session code holds the wrong LAN address**
On a machine with several network adapters the game can pick the wrong one. Set `OMSI_LAN_IP=a.b.c.d` before starting the host to offer that address first ([Environment variables](DEBUG_FLAGS.md)).

**The game could not open a session**
Another program may use the port, or a firewall or antivirus blocks it. Close the game and start the duty again. The launcher's **Technical details** show the exact error.

## Details

- In multiplayer, the time speed is the host's or the server's. The optional passenger connections between lines are off.
- Each game sends its bus's state up to 20 times a second (5 while nothing changes), about 60 bytes. Everything else is text. The host checks everything it receives and limits how much each player may send.
- Each game also sends all script variables of its bus (floats and strings up to 1 MiB): the changed ones 10 times a second, the rest in turn. A player who joins late gets the whole state.
  When two players have different versions of a bus, variables both versions have are still passed by name. `OMSI_NO_VAR_SYNC=1` turns this off.
- Matrix displays and other script textures come from the bus's owner. Both games need the same bus with the same texture slots. Free textures are covered in [Freetex images](FREETEX_SYNC.md).
- `(T.L.name)` and `(T.F.name)` script sounds come from the bus's owner (the host for AI vehicles), once each and in order. Your game plays its own installed sound file. Sound files are never transferred.
- AI vehicles' scripts read the game date, time, weather and sun through `L.S.*` from their initialization. A joining game's copies of the AI buses get the host's timetable state before their scripts start.
- A change of the weather travels with the seconds it takes, so the sky and the light change alike in every game. Traffic lights the host has not told of for 10 seconds run by themselves in your game.
- How the AI traffic travels to joining games is described in [The traffic table](TRAFFIC_TABLE.md).
- **Settings → General → Discord: multiplayer and the number of players** shows your session in Discord.
