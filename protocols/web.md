# A page of the web

`hearth-web` shows one page of the web, full screen, until it gives an answer: the
page on which a player signs in to a [store](store.md), as the
[recipe](recipe.md#the-page-that-signs-in) of the store names it
([ADR 0063](../docs/adr/0063-stores-installed-apart.md#signing-in)).

## The request

One JSON object on standard input, up to the end:

```json
{
  "page": "https://accounts.example.org/sign-in?client=store",
  "hosts": ["example.org"],
  "answer_page": "https://example.org/signed-in",
  "answer": {"parameter": "code"},
  "language": "fr"
}
```

`answer` has a `parameter` of the address of the last page, or a `member` of the JSON
object that this page is. `language` is the code of the language that the player reads.

It runs in a unit of its own, which `hearth-games` starts: the sandbox of a
[game](engine-manifest.md) with the display, a pointer that the controller moves
([ADR 0056](../docs/adr/0056-a-pointer-moved-by-the-controller.md)) and the
[network of a program](../docs/adr/0059-the-network-of-a-program.md), which it asks for
itself. It has no sound, no controller and no file of the player.

## While it shows

- A page takes the place of the one before only when it comes by `https` from one
  of the `hosts`, or from a host under one, without a port. Otherwise the
  one before stays. What a page is made of, such as a check against robots, can
  come from elsewhere.
- What would open in a window of its own opens in place of the page, when it has an address
  by `https`. The script that asked for that window does not get it. There is no menu, no
  download, and nothing of the console that a page can ask for.
- It starts with no cookie, and leaves nothing on the disk.
- Its text grows with the lines of the screen, from 720 of them.
- Its window comes once the first page is there with all its parts, or five seconds after
  that page began to come. The page that has the answer does not show.

## The outcome

One JSON object, on one line of the standard output, then it ends:

| Object | Meaning |
|---|---|
| `{"answer": "…"}` | The answer, which signs in: it goes to the program of the store alone, and to no journal. |
| `{"failed": "unreachable"}` | The first page did not load. |
| `{"failed": "unexpected"}` | The last page has no answer, or what shows the pages stopped. |

It says nothing when its window was closed.
