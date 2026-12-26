"use strict";

// An evening's requests can span more than 24 hours.
function secondsToDate(seconds) {
    var whole = Math.floor(seconds);
    var hours = Math.floor(whole / 3600);
    var minutes = String(Math.floor(whole / 60) % 60).padStart(2, "0");
    var secondsPart = String(whole % 60).padStart(2, "0");
    return (hours ? hours + ":" : "") + minutes + ":" + secondsPart;
}
