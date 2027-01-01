pragma Singleton

import QtQml

// The words for what the space tells of a title.
QtObject {
    // What a part is called among the others, which has a number, a name or both.
    function name(title: var): string {
        const place = numbered(title);
        if (place === "")
            return title?.name ?? "";
        //: %1 is "Volume 3" or "Chapter 12", and %2 its own title.
        return title.name === "" ? place : qsTr("%1: %2").arg(place).arg(title.name);
    }

    // The same where there is little room.
    function shortly(title: var): string {
        return numbered(title) || (title?.name ?? "");
    }

    // A part away from what it is a part of.
    function full(title: var): string {
        const place = shortly(title);
        if (!title?.by || place === title.by || numbered(title) === "")
            return place;
        //: %1 is a series of books, and %2 "Volume 3" or "Chapter 12".
        return qsTr("%1 · %2").arg(title.by).arg(place);
    }

    function numbered(title: var): string {
        if (title?.volume !== undefined)
            //: %1 is the number of a volume of comics.
            return qsTr("Volume %1").arg(title.volume);
        if (title?.chapter !== undefined)
            //: %1 is the number of a chapter of a manga.
            return qsTr("Chapter %1").arg(title.chapter);
        return "";
    }

    // How long it is, from a number of seconds; empty for none.
    function time(length: int): string {
        if (length <= 0)
            return "";
        const two = part => String(part).padStart(2, "0");
        const [hours, minutes, seconds] = [Math.floor(length / 3600), Math.floor(length / 60) % 60, length % 60];
        return hours > 0 ? `${hours}:${two(minutes)}:${two(seconds)}` : `${minutes}:${two(seconds)}`;
    }

    function number(number: int): string {
        return Number(number).toLocaleString(Qt.locale(), "f", 0);
    }

    // The same as `pages`, at the foot of a page.
    function numbers(first: int, last: int): string {
        //: The numbers of two pages of a book that are side by side.
        return last > first ? qsTr("%1 – %2").arg(number(first)).arg(number(last)) : number(first);
    }

    // The pages that are seen, from 1; `last` may be the first too.
    function pages(first: int, last: int): string {
        if (last > first)
            //: Two pages of a book that are side by side.
            return qsTr("Pages %1 and %2").arg(number(first)).arg(number(last));
        return qsTr("Page %1").arg(number(first));
    }
}
