# Career and companies: where we are going

Working plan, written on 2026-12-31. It says what the mode is meant to be, what exists, what is
missing and in which order to build it. The idea comes from
[#1072](https://github.com/openOMSI-org/openOMSI/issues/1072). Nothing here is promised for a version.

## The goal

**You work for a bus company, or run one, with real people.** The company has buses that everybody
shares, lines to serve, money, and a depot where you meet. It goes on living when you are not there.

It is part of the game, not a program beside it: you never leave openOMSI to take a trip, look at the
company or repair a bus. And it looks and feels like a game of today.

An evening that must work:

1. Ada founds a company in the game, without any server of her own, and gives Ben and Chloé an invitation code.
2. All three meet on foot in the depot, where the company's buses are parked.
3. Ada gives Ben the 07:42 on line 5 with bus 204. Chloé picks a free trip herself.
4. They drive out of the gate and meet on the same map, in the company's livery.
5. Ben comes back. Bus 204 now has his kilometres, his empty tank and his broken indicator.
6. The company is paid, Ben is paid, and Chloé takes bus 204 to the workshop.
7. The next day Ada opens the launcher, sees all this, and buys a bus.

## What makes it good to play

- **Everything where you are.** The board hangs on the depot's wall, the workshop is a place you walk into,
  and the same board and messages open over the picture while you drive. The launcher shows them too.
- **No forms.** Taking a trip is one press. The game sets map, bus, line and time by itself.
- **You see the company live.** Its buses are on the road in its livery, its name is on the depot, its
  colleagues are on the map, and hired drivers really drive.
- **Short evenings count.** One trip of twenty minutes brings the company forward. No fine for having a life.
- **Things happen.** Incidents and characters of the solo career also come to shared companies.
- **Yours to run.** Alone offline, on your own server, on a computer or a phone.

## Rules for every part

1. **Nobody has to host.** Players open the company's map and find each other there. The company's book is
   kept by a small online service; a group with its own dedicated server may keep it there instead. Alone, it
   stays on your computer. The same rules run in all three.
2. **The home decides.** Money, buses, trips taken and roles are changed by the company's home only.
   A game asks; it never says "I now have 5000".
3. **The company is not the session.** A session has one map; a company may serve several. Its office
   opens without joining one.
4. **Solo stays offline and complete.** No account, no server, and nothing taken away from it.
5. **Solo money never enters a shared company.** `career.json` is a file anybody can edit.
6. **Share the bus, not its files.** See below.
7. **No lost frames.** Company work stays off the frame's thread and costs nothing when unused.
8. **Every page also exists on phones and in the Swift launcher.** The visit of the depot may be left
   out on a device that cannot hold it.

### A room without a host

Two things need a home, and they are not the same:

| | What it is | Where it lives |
|---|---|---|
| **The book** | Members, money, buses, trips taken. Small, changes a few times an hour, must never be lost | The company service, always there |
| **The world** | AI traffic, people at the stops, lights, clock. Heavy, changes all the time, may be lost | In the game of one of the players present, chosen by the game itself |

The first player to open the map runs the world without having to know it. When they leave, another game takes
over and the drive goes on. Nobody invites, nobody closes the room for the others. The service only tells
the players of a company where the room is; it carries no positions.

Every game simulating its own part of the world, with no game in charge, is ruled out: players side by side
would see different cars, and nobody could settle who has a passenger or a trip.

#### How the world changes hands

The network code stays a star: one game in charge, the others joined to it. A *room* is only a name the service
knows. Behind it sits an ordinary hosted session, and a change of hands is **a new session on the same map**.

1. While everybody plays, each game that agrees keeps a place to host from ready: its own key and port. It tells the
   host, and the host tells all of them who is next in line, a computer before a phone.
2. The host leaves. The first in line stops mirroring the world and starts simulating it, on the map it already has.
   A host that goes silent for eight seconds is replaced once two players miss it. A player who misses it alone looks
   for it for some thirty seconds, as their own line may be the one that is down.
   Two players behind one line that fails miss the host together and make a room of their own. The host and those who
   still hear it keep theirs: it stays two rooms, as nothing joins them again before the company service does.
3. The others already know where to go. They join it by themselves, and go to the second in line if the first does
   not answer.
4. Everybody keeps their bus, their passengers on board and their duty: these already live in each player's own game.

This needs no service, so it can serve every session that players host. The company service only tells
newcomers which room is open. A room cut in two by a broken line becomes two rooms; the service then names the one
that newcomers join.

A first version is in the game for trials, off unless `OMSI_LAN_HANDOVER` is set (`omsi_lan::heirs`,
`app_impl/succession.rs`). A game leaves a session and joins another on the same map without loading it again
(`app_impl/rooms.rs`, `app_impl/room_world.rs`), and the change of hands is built on that.

Tried with three games on one computer (Grundorf): when the host left, the others were together again within a second;
when it was killed, after ten seconds. Buses, clock and weather stayed. The traffic and the people on the pavements
start anew.
Tried the same way with a driver on line 76, once as the next host and once as a guest: the duty went on, and the
people on board stayed, and some got off at their stops before the trial ended. Tried between a Mac and a Linux
computer in one local network, joining with the launcher's button: when the host left, the others were together again
after a second, and the first host came back. A next host whom nobody reaches costs a minute, then the one after takes
over. Still to try: the internet.

The address of a game in line is told to the other players, as a host's is today. A player must have agreed to
that: the launcher asks before the first room, and a switch beside the rooms changes the answer. A game in streamer
mode is never in line. Whoever said no, or is in streamer mode, still joins rooms and opens one with *Open the
company's map*, but never takes one over: without somebody else in line, the room ends with its host.

A new session has its own key, so nothing secret is passed on. Bans belong to the company and come from the service.
The change of hands does not depend on the service.

### How the book is kept

- **One object for each company** in a Cloudflare Worker, with its own small database, as `services/friends` has one
  for all friends lists. Requests of one company are handled one after the other, so two members cannot take the
  same trip.
- **The rules are the Rust code of stage 1**, built to WebAssembly for the service and used directly by the solo
  career and by a dedicated server. Tried in Cloudflare's own engine on one computer (`crates/omsi-company-wasm`,
  117 KB compressed): an order takes about 1 ms, two members who buy the same bus at once get one bus, and the
  company is still there after a restart.
- **Every change is an order with a number of its own** ("take trip 12"). Sent twice, it counts once.
- **The game keeps results that could not be sent** and sends them later.

### What "sharing buses" means

Everybody in the company uses **the same bus**: model, livery, number, plate, kilometres, fuel, dirt,
faults. That is a small record, kept by the company's home. The bus's files are a separate matter:

| The member | What happens |
|---|---|
| has the bus installed | Drives it, with the company's record |
| lacks it, and the server may pass it on | Gets it by the existing way: `mod_sharing = 1`, the author's `openomsi-share.txt`, an admin's approval ([Sharing](MULTIPLAYER.md#sharing-and-paid-content)) |
| lacks it otherwise | Sees who made it and the link when the author gave one, and is offered another bus of the fleet |

The company adds no new way for files to travel. A game that a player hosts sends none.

## What exists

| Part | State |
|---|---|
| Solo career: roster, pay, reputation, incidents, six chapters, endings | Done (#5559), `omsi-campaign` |
| Solo company: loan, buses new, used or leased, hired drivers, contracts, tenders, depots, inspection | Done (#5559), `omsi-campaign/src/firm.rs` |
| Company identity: name, logo, colour, fleet, lines, export and import | Done (#4866), `omsi-company` |
| Drive a company line from its row | Done (#5668), not in the Swift launcher |
| Each contract is a line of the company | **Open: #5669**, approved, in conflict with `main` |
| Depot you walk in, with your buses in it, and its surroundings | Done (#5626, #5676), solo only |
| A shift that begins at the depot | Done (#5685), solo only |
| Buses that keep their wear, fuel and kilometres | Done, solo only (`depot.json`) |
| Mark for each trip | Done, computed by the player's own game |
| Dedicated server, 64 players, web panel, dispatcher role, duty given to a player | Done (#5148, #5259). A duty is given to somebody connected now; it is not kept, reserved or paid |
| Chat, voice, blocking, reports, friends list | Done |
| Members, invitation, a company's own session, shifts, visit history | Written by @arthurbritol in #4869, #4870 and #4871, **closed without a merge** on 2026-12-28 |

Two facts in the code shape the work:

- `firm.rs` holds the rules of a company (`Office`): who acts, on which day, from which purse. The solo career
  uses it through `owner.rs`; a company with members will use it directly.
- `depot_visit.rs` parks no company buses when the game is in a multiplayer session.

## What is missing

"Solo" means that it exists for one player only.

| For a company with several players | Us | Stage |
|---|---|---|
| Found a company, apply, be accepted, public or private | No | 2 |
| Roles and rights for each employee | No (server roles only) | 2 |
| Trips reserved by one driver, given by a dispatcher, or free | No | 3 |
| Drivers say when they are free; planning by the week | No | 3 |
| Pay split between driver and company | Solo | 3 |
| Shared fleet, bus reserved for a trip | Solo | 5 |
| Damage reported, checked, then repaired in the workshop | Partly solo | 5, 8 |
| Refuel, clean, repaint, change the plate, inspection | Solo | 5 |
| Depot where the members see each other | Solo | 6 |
| Cancel a shift, stand in for somebody | No | 8 |
| Training and permits | Partly solo | 8 |
| Loans; insurance, invoices, taxes | Loans solo; the rest no | 8 |
| Concessions for maps, their price following demand | Contracts and tenders, solo | 8 |
| Company mailbox, messages between players | Solo mail from the story | 8 |
| Speed cameras and fines | A plugin shows fines; they do not touch the pay | 8 |
| Rankings of drivers and companies | No | 9 |
| Colleagues live on a map | On the session's map | 8 |

## What to build, in order

This plan sets the design. It is written anew for a company without a host, not laid over #4869 to #4871, where the
owner's computer keeps the company. Good ideas from there are welcome (a key for each member, signed answers,
approval of newcomers), and what is taken over names its author.

Each stage is useful by itself and is one pull request, or a few that follow each other.

### 0. Close what is open
- [ ] Merge #5669 (conflicts in the changelog and `companies.yml`).
- [ ] **Trial of the change of hands**, before anything is built on it: two computers and a phone on Berlin-Spandau,
      the first one leaves, then once more with its game killed. Measure how long the picture stops, what
      vanishes, and whether everybody keeps their bus, passengers and duty.
- [x] Trial of the rules in WebAssembly inside a Worker.
- [ ] Tell @arthurbritol about this plan, so that nobody works on the earlier design in vain.

### 1. A company that does not need the solo career
- [x] Take the company's rules out of `Campaign`: every action says who acts, and the company has its
      own purse, date and journal.
- [x] The solo career uses the same code; an existing `career.json` loads unchanged.
- [x] Tests: the same actions give the same figures before and after.

*Done when* nothing has changed for the player. The old and the new code played the same six careers of 420 days
(three difficulties, rich and poor) with the same result, byte for byte. A contract's reputation and the rival's name
are still told by whoever keeps the company (`omsi_campaign::Office`).

### 2. Members and the company service
- [x] A small service keeps the companies (`services/companies`), with the rules of stage 1 as they are. Written and
      tried on one computer; it is not online.
- [x] A save of a company as a file, for its director. The service seals it, so that it cannot be changed; the members
      are not in it.
- [ ] Before it opens: what is kept and for how long, how to delete it, limits against abuse, reports of names
      and logos.
- [x] The service knows a player by a key and a signature on every request. Steam is not needed.
- [x] The launcher makes that key, keeps it and speaks with the service (`omsi-shared-company`).
- [x] The page: founding, joining, members, roles, requests, invitation, devices, in the web and the Swift launcher.
      Hidden until the service is online (`ONLINE` in `omsi-shared-company`), or with `OMSI_COMPANIES_URL`.
- [x] The rules (`omsi_campaign::members`): invitation code, application, acceptance, leaving, exclusion, handing over.
- [x] Roles: director, dispatcher, workshop, driver, trainee, with rights checked by the company's home.
- [ ] The office from the service, without joining the map: in the launcher and in the game's own menu,
      from one set of texts and rules.
- [x] One player on several devices (`services/companies/players.js`). The service
      knows which keys belong to one player:
  - with Steam (the sign-in of the friends list): signing in on another device gives the same player back, also when
    the first device is lost;
  - without Steam: a code shown on the first device, good once and for ten minutes, adds the second one;
  - the player sees their devices and can remove one. A key alone cannot change the Steam account of a player;
  - the service keeps the list of a player's companies, so that a new device finds them.
- [x] Nobody passes for somebody else: two members of a company cannot have the same name or one that looks the same,
      and a player who signed in with Steam has a mark beside the name.
- [x] A director can hand the company over.
- [ ] Buses, lines and money of a shared company: its market needs the lines and buses of a map, which a member's game
      has to send (with stage 3).

*Done when* three people on three computers are in one company, and it is still there when all of them have switched off.

### 3. The board: who drives what
- [x] Rules, service, launcher commands (`board.rs`, `omsi-shared-company/src/duties.rs`) and pages (`shared-board.js`, `SharedBoard.swift`).
- [x] Trips come from the timetable of the maps the company serves. Each launcher reads its own; the service keeps only
      who holds what.
- [x] A trip is free, reserved, on the road, done or missed, and only one person can hold it. A
      planner can take it back at once; what nobody brought home by the end of the next day is missed.
- [x] Take a free trip, or give one to a member who is offline. One press starts it with everything set.
      Alone, or *With the others* in the company's room.
- [x] In the game: *Company shifts* in the pause menu has the player's own shifts: start the next one on the map that is
      open, end the one on the road and see its pay, without going back to the launcher.
- [x] Take a free trip of today from that page too, on the map that is open.
- [x] Which trips of a shift were driven: each trip has its number in the tour, and each is paid once. One left out is free again.
- [x] Members say when they are free; the dispatcher sees the week.
- [x] The result goes to the company's home, which pays driver and company once, even if it is sent twice.
- [x] The days go by with the calendar: hired drivers, Sunday's accounts, a new market each week.
- [ ] A trip driven on a dedicated server is **witnessed**: the server checks time, stops and distance itself.
      Any other trip counts as **declared**: paid if the company allows it, never in a public ranking.
- [ ] The company chooses its clock: one for all, or free.
- [x] *I have a little time*: one button finds a free trip of today that is over in 10 to 45 minutes, on the maps
      installed here, and sets out with a company bus that is at home, or one of the player's.
- [x] The same shift each week, two weeks ahead like all others. A week on which somebody has it already is left out.
- [x] *I cannot drive this one*: the others are told and asked. It stays its driver's until somebody takes it.

*Done when* the evening above works from step 3 to step 6 without the shared bus and the depot.
The players still meet in a session that one of them hosts, as today.

### 4. The room without a host
- [ ] What the trial of stage 0 showed, made solid: choice of the next game, lost connections, players still loading.
- [x] Whoever is not in line, or joined too late to hear of it, goes on by itself instead of waiting for nobody.
      In streamer mode a game does not host: it plays on alone when it has looked for the host for a minute, as today.
- [x] A next host the relay knows is waited for up to three minutes, as its tunnel may need a second start. A room that was
      split all the same meets again: whoever is not in the one the service knows goes back to it.
- [x] Timetable buses go on after the change: each tour keeps its bus, at the place the timetable puts it then.
- [x] A crash is noticed after eight seconds when two players miss the host. Through the tunnel it still takes thirty.
- [x] A ban holds in every session of the room, that of a machine as the address it was last seen at. Somebody put out of the company is told no room any more.
- [x] *Open the company's map* joins the room when there is one, else opens it.

*Done when* three players drive, the first one leaves, and the other two finish their trips.
**This is the first version worth announcing.**

### 5. The shared fleet
- [x] The record of each bus is in the company's home (`fleet.rs` in `omsi-campaign`), with the wear as `depot.json`
      has it. While it is driven the bus stands in the player's own depot, so the game treats it like one of theirs.
- [x] Setting out with a bus locks it until the duty is over, put back or missed; the end of the duty writes its state.
- [x] The wear of a company bus is kept at each stand, at most once a minute, so a crash does not lose it.
- [x] Each company, solo or shared, has its currency (`currency.rs`): a fixed rate of the game's own, for the display
      only. Chosen when it is founded, changed by a director under *Accounts*.
- [x] Livery, number and plate are set by the company, not by the driver.
- [x] A bus of the company can be chosen in the pause menu too, else a shift begun there is driven with the one the player is in.
- [x] Bus not installed: named and not offered, with its author and their page when the bus says so (`openomsi-share.txt`),
      else with its folder. The member who opens the office for the week tells it to the company.
- [x] Wash, repair, inspection: paid by the company, for the workshop and who plans. Everybody may refuel, which costs
      nothing more, as the company pays the fuel by the kilometre. The next driver's game does the work to the bus.
- [x] **The bus's logbook**. A driver leaves a note ("rear door sticks now and then"), the
      workshop writes what it did about it, and the next driver reads both when they take the bus.
- [ ] After the first version: **relief at the terminus**. A colleague in the room takes the bus over for the trips
      that are left, with its fuel, faults and real delay. The first driver keeps it until the other has accepted; the
      service hands it over in one order, so that the bus has one driver and each trip is paid once. To be tried
      with either of them losing the connection in the middle of it. It needs to be known which trips were driven (stage 3).

*Done when* two members drive the same bus one after the other and the second finds what the first left.

### 6. The depot together
Comes next, right after what the service needs to open.
- [ ] Try first, in a short test: how players go from the depot to the map and back, since a
      session runs one map. Either the depot is a small room of its own, or the depot stays a place
      each player sees with the others added to it.
- [ ] Company buses parked in it, the same for everybody, as many as each computer can hold.
- [ ] Places to walk up to, each doing one thing with one key, for everybody in the depot. They are
      objects with `[openomsi_use]`, so that a map maker can place them:
  - [x] the board: see the day, take a shift and a company bus, set out through the gate;
  - [x] the coffee machine;
  - [ ] the workshop, the wash hall, the pump: the same works as in the office, on the bus that stands there;
  - [ ] the break room: a place to sit with the colleagues, the company's news on the wall.
- [ ] Solo players get the same places for their own company.
- [ ] Out of the gate and into the session, as #5685 does alone.
- [ ] The depot grows with the company.

### 7. A company on its own server
- [ ] A dedicated server keeps the book itself, in its own folder, for groups who want everything at home.
- [ ] Move a company from the service to a server, and back.

### 8. A deeper game
Pick by what players ask for. Each is small once stages 1 to 5 stand.
- [ ] Stand-in for a colleague, cancelling a shift, points that make it fair.
- [ ] Damage reported by the driver, looked for and repaired by hand in the workshop.
- [ ] Training and permits by bus and by map, with a test drive.
- [x] Each member's last eight weeks, a ranking within the company, and a weekly target with a bonus.
- [x] The drivers' share of the pay is the company's choice, for shifts taken from then on. 35 % until it chooses.
- [x] A few words, a colour and a picture of the company.
- [ ] Tasks.
- [ ] Insurance, invoices, concessions.
- [ ] Speed cameras and red lights that count in the pay, for everybody alike.
- [ ] Hired drivers seen on the road, in the company's buses, on trips no member took.
- [x] Messages for everybody in the company, what was done in the last 30 days, and what is new for the player (a shift
      given to them, a request to join, their own acceptance): `news.rs` and `notices.rs`, the *News* tab.
- [ ] Notes on staff, live map of colleagues.
- [ ] On that map, for the dispatcher: the gaps between the buses of a line. When two run close together and the next
      is far behind, hold the second at the terminus; its driver is told in the game.
- [ ] A spare bus: when one breaks down, the dispatcher moves its shifts to another that fits, in one go. Shifts would
      have to name their bus beforehand; today it is chosen on setting out.
- [ ] Works that take time, with the hour the bus is back and the shifts in its way. Today they are done at once.
- [ ] The same company tools for the solo career where they make sense.

### 9. Public companies
- [ ] A list of companies with their vacancies, a public page for each.
- [ ] Rankings, from witnessed trips only.
- [ ] Rules for names, logos and descriptions; reports; somebody to read them.
- [ ] What is kept, for how long, and how to delete it: privacy text and store forms first.
- [ ] Backups that have been restored once as a trial.

## Not in this plan
- Real money, or anything bought with it.
- Tax returns and paperwork for their own sake: much work, little fun.
- An account that everybody needs.
- A new way to pass on buses or maps.
- One world map for all companies at once.

## Decisions
The first column is what the plan assumes until somebody decides otherwise.

| Assumed | Other way | Why |
|---|---|---|
| A small company service, no host needed | A dedicated server for each company | A company must be there when its founder sleeps, and few players can run a server |
| The world runs in one player's game and moves on | True peer to peer | One traffic and one truth for everybody |
| Board before the common depot | Depot first | The depot is a fine place, but needs something to do in it |
| One company per player | Several | Simpler pay and planning |
| Common clock or free time, set by the company | Real time only | Real time alone shuts out people who only play at night |
| Management on phones from stage 2 | Computers first | The office is only pages |
| Public companies last | First | Moderation and personal data need people, not only code |

## Risks
- **Taking over the world** is the hardest part and has never been done here, which is why its trial comes first. If it fails, a session ends
  with its host as it does today; the company itself is not touched.
- **The service is ours to run**: cost, faults, personal data. Its free limits must be measured before it opens.
- **Cheating.** The mark comes from the player's own game, whose code is open. Witnessed trips limit it;
  they do not end it. Private companies are built on trust, so rankings come last.
- **Lost companies.** Months of play in one place: backups and export from stage 2.
- **Different timetables.** Two versions of a map give two boards. The company's version counts, and a
  member with another one is told before taking a trip.
- **Too big at once.** #4869 to #4871 waited because each carried the one before. Merge each stage first.
