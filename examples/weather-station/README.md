# Weather station

A display that shows what a weather station sends while someone is there to
look. The line to the station is a channel, and a recorded station serves it.

## Problem

A station sends a reading whenever it has one. The display should ask for
them when someone comes, and show that person the newest reading, not each
one that came while nobody looked. It should also say when the line is down.

The station is a device. A test must play its readings, and its failures,
with no device there.

## Features

- A `channel`: values go out and arrivals come back, with no reply for each
  ([SVC-12][services], [SVC-14][services], [SVC-18][services]).
- An adaptor that calls the channel to serve two feeds ([SVC-13][services]),
  and an adaptor that serves the channel in HGL, a stand-in for the device
  ([SVC-9][services], [SVC-32][services]).
- `conflate`, which takes all that arrived as one, the newest
  ([SVC-16][services], [CSVC-11][core-services]).
- A channel call in a child that an `if` over a connection selects: it sends
  as the child starts, and what arrives meanwhile waits
  ([SVC-40][services], [CSVC-19][core-services]).
- The status of the line, read by one end and set by the other
  ([SVC-17][services], [SVC-34][services], [SVC-49][services]).
- A graph that is given the scale to show as a function, and a check under a
  lower limit on the copies made for such functions ([FN-17][functions]).

## How it works

`station.hgl` holds the channel, the display, the recorded station and the
tests. `day.hgl` is an application that plays a morning.

A channel names what is sent and what comes back:

```hgl
# The line to the station: commands go out, and degrees come back.
export channel station(command: str) -> f64
```

The display is an adaptor, the one place where a channel is called:

```hgl
export adaptor display serves temperature, line {
    let looking = awake()
    temperature = if looking { conflate(station("subscribe")) }
    line = told(station.status)
}
```

- While `looking` is true the call is live. It sends `subscribe` each time
  that begins ([SVC-40][services]).
- While it is false nothing is taken. Readings wait, and `conflate` merges
  them, so the next look finds the newest alone ([CSVC-11][core-services]).
- `station.status` is read outside the child, so it ticks whether or not
  someone looks ([SVC-40][services]).

The recorded station reads the command, as `station.command`, the name of the
channel's parameter ([SVC-32][services]). What it assigns to `station`
arrives at the display, and what it assigns to `station.status` is the state
of the line ([SVC-49][services]):

```hgl
export adaptor recorded{degrees: list<f64>, every: duration = 1s} serves station {
    let sent = readings(station.command, degrees, every)
    station = sent
    station.status = failures(sent)
}
```

A failure is an `err`, and the display reads the line as `failed`:

```hgl
fn failures(degrees: f64) -> result<channel_status, error> {
    when modified(degrees) {
        if degrees > 60.0 { return err(error(message: "the sensor is broken")) }
    }
}
```

An arrival never joins the cycle it is made in ([SVC-19][services],
[SVC-25][services]). Here it comes one smallest step later, a microsecond
([CSVC-12][core-services]). Someone who comes back sees the reading that
waits in that same cycle:

```hgl
test the_newest_is_shown_to_who_comes_back {
    bind display
    bind visitor
    bind recorded{degrees: [18.0, 19.0, 20.0, 21.0]}
    assert eval shown() == [1.000001s: 18.0, 6s: 21.0]
}
```

`shown_in` is given a function, so the compiler makes a copy of it for
`fahrenheit` ([FN-17][functions]). The copy calls the feed `temperature`:

```hgl
# The newest temperature in the scale that `scale` gives.
fn shown_in(scale: fn(f64) -> f64) -> f64 => scale(temperature())

fn fahrenheit(celsius: f64) -> f64 => celsius * 1.8 + 32.0
export fn shown_in_fahrenheit() -> f64 => shown_in(fahrenheit)
```

## Run it

```console
$ hgl test . --target hgraph
...
passed   executable  examples.weather_station::each_reading_is_shown
...
passed   executable  examples.weather_station::the_newest_is_shown_to_who_comes_back
...
```

The application plays seven readings, a second apart. The visitor leaves after
two seconds and comes back at six:

```console
$ hgl run .
1970-01-01T00:00:01.000002Z  18.0
1970-01-01T00:00:06.000001Z  20.0
1970-01-01T00:00:06.000002Z  20.5
1970-01-01T00:00:07.000002Z  21.0
ran examples.weather_station.day on hgraph: 4 publications
```

At six seconds the display shows 20.0, which came while nobody looked. The
sixth reading is made in that cycle, and arrives one step later.

`hgl check` runs nothing. It accepts the example under the default limits:

```console
$ hgl check .
checked 2 files in 1 module and 1 application: no errors
modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run
```

`--instance-size-limit` bounds how much one copy for a given function may
hold. Under a limit of 1 there is no copy of `shown_in`, so the services that
the test in Fahrenheit needs are not known, and the check refuses that run
with `admission.graph_unmade` ([SVC-11][services]):

```console
$ hgl check . --instance-size-limit 1
? 1
checked 2 files in 1 module and 1 application: 1 error
modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run
```

A command for a target takes the same option. Under the limit of 1 `hgl emit`
reports the same error and writes no file:

```console
$ hgl emit . --target hgraph --out written --instance-size-limit 1
? 1
nothing written: the hgraph target does not write all of the program yet
```

The [limits of lowering](../../docs/architecture/cli.md#limits-of-lowering)
lists the other limits and the defaults.

### Left out

- A real station. A native adaptor serves the same channel, in C++, as
  [Venue link](../venue-link/README.md) shows.

[services]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/services-and-adaptors.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[core-services]: https://github.com/hhenson/hgl_core/blob/main/spec/services.md
