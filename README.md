# Trip Planner

A small desktop app to plan a trip: dates, flights, hotels, transport, day-by-day plan,
checklist and budget, with export to OneNote.

## Proposals

Compare different date options (say 8–24 April and 17–31 May). Each proposal has
its own flights, hotels, day plan and costs; the checklist, currency and budget
are shared. Add them on the "Proposals" tab and switch with the selector at the
top. Export covers the selected proposal plus a comparison table.

## Screenshots

Take one with Win+Shift+S, then click "Paste screenshot" under a flight or hotel.
Click a thumbnail to enlarge it. The pictures are saved in the `screenshots`
folder next to `trip.json` (copy both to back up) and are included in exports.

## Ideas

Free-form pages, shared by all proposals. Click to choose a spot, double-click to
type, Ctrl+V to paste text or pictures. Drag the bar above an item to move it,
drag its lower-right corner to resize. "Send this page to OneNote" keeps the
layout; it uses the section picked on the Export page.

## Route map

"Route map" shows the stops of the selected proposal, in order, with
straight-line distances. The stops follow your transport, day cities and hotels
until you reorder, add or remove one. Well-known places are found automatically;
for others press "Place" and click the map. Map tiles come from OpenStreetMap,
so this page needs internet (tiles are cached in `map-cache`).

Each stop shows when you arrive and leave, worked out from the itinerary. Change
a date and the route becomes your own list; "Reset to itinerary" undoes that.

Days are coloured in the day planner and exports: purple for travel days (when you move between
cities, or tick "Mark as TRAVEL day"), blue for a day trip, green for a day in one city. Moving wins if a day
is both.

The itinerary follows the route. Changing a stop's dates moves the joining stop
with it, and reordering, adding or removing stops re-dates them. The city of a
day comes only from the route map; a day it does not cover says "Unknown", and
a travel day shows both places ("Tokyo → Kyoto"). Changing the first day of
the trip moves day plans, route dates and unbooked bookings along. The dates of
any proposal can be changed on the Proposals page or, for the open one, Overview.

A small calendar on the right of every page shows the days in the same colours.
Click a day to open it in the day planner.

## Day trips and save file

Add day trips on the "Route map" page; they are drawn as dashed lines from where
you sleep that night. Exports include a picture of the route. On the "Export"
page, "Save to file…" writes the whole plan with its pictures into one `.jplan`
file, and "Open save file…" loads it again.

## Return flights

Tick "Return trip" on a flight when one price covers the way there and back,
then fill in the dates and times of the flight home.

## Prices per person

Tick "Per person" on a flight or hotel when the price is for one traveller; it is
then multiplied by the number of travellers (set on Overview) in all totals.

## Run

    cargo run --release

The built program is `target\release\trip-planner.exe`.

## Your data

Saved automatically to `%APPDATA%\JapanPlanner\trip.json`. Copy that file to
back it up. Set `JAPAN_PLANNER_DATA` to use a different file.

## OneNote

On the "Export" page:

- **Load my sections → Create page** (desktop OneNote): adds a new page with
  tables and to-do checkboxes. It never changes existing pages.
- **Copy for OneNote**: paste with Ctrl+V into any OneNote.
- **Save as HTML file**: opens the page in your browser and shows a link to it. It asks where to save (starting in the folder used last time) and writes `trip-planning.html`, a
  designed page for reading, sharing or printing to PDF (Ctrl+P in a browser). It uses the
  light or dark choice from Settings, and always prints light.
- **Save shareable version**: the same page, suggested as `trip-planning-shared.html`, for other people
  or for putting online. It leaves out prices, the budget, booking codes, hotel addresses,
  screenshots, notes, the checklist and packing list, other proposals and the number of
  travellers. Dates, places, hotel names, flight numbers and activities stay in.

The export is one way: edits made in OneNote do not come back into the app.

Screenshots in the web page are reduced to at most 1400 pixels wide and saved as JPEG, so
the file stays small enough to share. The originals in the app are not changed.

**Password**: fill in the optional password before exporting and the page is encrypted
(AES-256, key from PBKDF2). It asks for the password in the browser and is unreadable
without it. The password is not saved and cannot be recovered. Anyone who has the file
can keep guessing, so use a long one for a page that goes online.

## Activities and schedule

- **Activities**: write down things to do, with a title, a location (usually a city), a
  description and screenshots. Both pages list them by location, in the order of your route.
  The list is shared by all proposals. **Save** stores one; a saved one shows just its title (click to open it) and stays as it is until
  you press **Edit**. **Delete** removes it (Undo brings it back).
- **Schedule**: drag one onto a day (or click it, then click the day). Drag it between
  days to move it; the cross takes it off. What is on a day is an ordinary activity, so it
  also shows in the day planner and the exports, with its description and pictures under it.
  The shareable web page shows only the name.

## Tests

    cargo test

The tests never start or change OneNote.

## Installer

`powershell -ExecutionPolicy Bypass -File installer\build.ps1` builds
`dist\TripPlanner-Setup-<version>.exe`. It installs for the current user, adds a
Start menu entry and an uninstaller, and never touches your saved plan.

## Android

The phone app is the same Rust code with a one-column layout. A small Java
activity (`android/java`) provides the keyboard, pickers, clipboard and web view.

    powershell -ExecutionPolicy Bypass -File android\build.ps1

builds `dist\TripPlanner-<version>.apk` for 64-bit ARM phones with Android 11 or
newer (add `-Emulator` to include x86_64). It needs the Android SDK and NDK, a
JDK, `cargo install cargo-ndk` and `rustup target add aarch64-linux-android`.

Keep `android\signing.keystore`: a phone only accepts an update signed with the
same key.

The phone keeps its own copy of the plan (see "Sync" below). Not on the phone:
creating OneNote pages (copy and paste instead).

## Packing list

Under Prepare. It starts with suggestions you can change or remove; "Untick all"
readies it for the way home.

## Sync, deadlines, tickets, calendar

- **Sync:** on one device use Export, "Create a shared file" and put it in
  OneDrive or Google Drive; on the other, "Use an existing shared file". Changes
  from both are combined. If both changed the very same field, the device doing
  the sync wins and the other version is kept as `trip.other-device-*.json`.
  `trip.before-sync.json` holds the plan from before the last incoming change.
- **Booking deadlines:** "Book from" and "Cancel free until" on flights, hotels,
  transport and activities. The Overview lists what is coming up.
- **Tickets:** PDFs, pictures and documents up to 15 MB each, included in save
  files and sync.
- **Calendar:** Export writes an `.ics` file. Airport times in Japan are read as
  Japan time, others as the time zone of the device that makes the file.
- **Google Maps:** buttons on hotels, transport, activities and route stops.

Anything removed can be brought back with the "Undo" bar (or Ctrl+Z on a PC)
until the app is closed. Edits made since are kept.
