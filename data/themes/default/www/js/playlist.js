/*
    Scripts related to the playlist tab.
    Most of these are click events on the playlist tab.
*/
"use strict";

// The server supplies times and confirmations from the same queue snapshot.
$("#refresh-playlist").click(function () {
    $.get("api/getCurrentPlaylist.json", function (data) {
        clearList("playlist-songs");
        clearList("playlist-songs-sortable");
        $.each(data, function (iterator, songObject) {
            var songMeta = "";
            songMeta += songObject.Language.length > 0 ? " | " + songObject.Language : "";
            songMeta += songObject.Edition.length > 0 ? " | " + songObject.Edition : "";
            songMeta += songObject.ProvidedBy.length > 0 ? " | " + songObject.ProvidedBy : "";
            songMeta += songObject.Comment.length > 0 ? " | " + songObject.Comment : "";
            var position = String(iterator + 1).padStart(2, '0') + ".";
            var errorMeta = songObject.HasError ? "⚠️" : "";
            var row = $("<a>", {
                href: "#",
                "class": "list-group-item"
            });
            var requester = songObject.RequestedBy ? "[" + songObject.RequestedBy + "] " : "";
            var description = errorMeta + position + " " + requester + songObject.Artist + " - " +
                songObject.Title + songMeta;
            var start = (songObject.Confirmed ? "" : "~") + secondsToDate(songObject.StartsIn);
            row.append($("<span>").text(description));
            row.append($("<span class='playlist-time'>").text(start));
            row.append('<span class="glyphicon glyphicon-info-sign"></span>');
            songObject.Position = iterator;
            songObject.PositionStr = position;
            row.data("modal-songObject", JSON.stringify(songObject));
            row.clone(true).attr("id", "playlist-songs-" + iterator).appendTo("#playlist-songs");
            row.attr("id", "playlist-songs-sortable-" + iterator).appendTo("#playlist-songs-sortable");
        });
    });
});

$("#playlist-songs, #playlist-songs-sortable").on("click", "a", function (event) {
    event.preventDefault();
    var jsonSongObject = $(this).data("modal-songObject");
    var songObject = JSON.parse(jsonSongObject);
    var title = songObject.PositionStr + " " + songObject.Artist + " - " + songObject.Title;

    var tempElement = $("<div>");
    $(tempElement).load("playlist-song-modal-body.html", function (data) {
        window.songObject = songObject;
        $.ajaxSetup({
            cache: true
        });
        $.getScript("js/playlist-song-modal-body.js", function () {
            $("#modal-title").text(title);
            $("#modal-body").html(data);
            document.getElementById("dynamic-modal").showModal();
        });
    });
});

/*
    Whenever the playlist refresh toggle is changed we will check wether it's set to true or false.
    If true an interval will be globally set to click the refresh playlist button every 10 seconds.
    When set back to false this interval is cleared and the playlist will no longer be updated automaticly.
*/
$("#refresh-playlist-toggle").change(function () {
    if ($(this).prop("checked")) {
        window.document.userTurnedToggleOff = false;
        window.document.refreshToggleIsOn = true;
        window.IntervalSet = window.setInterval(function () {
            $("#refresh-playlist").click();
        }, 10000);
    } else {
        window.document.refreshToggleIsOn = false;
        window.document.userTurnedToggleOff = true;
        window.clearInterval(window.IntervalSet);
    }
});

/*
    Whenever the user clicks on the tab playlist it automaticly updates the (maybe) old playlist with the current playlist.
    This is triggered by the refresh playlist button.
*/
$("a[href='#playlist']").on("click", function () {
    if (!window.document.refreshToggleIsOn && !window.document.userTurnedToggleOff) {
        $("#refresh-playlist-toggle").bootstrapToggle("on");
        window.document.refreshToggleIsOn = true;
    }
    $("#refresh-playlist").click();
});

Sortable.create(document.getElementById("playlist-songs-sortable"), {
    group: "words",
    animation: 150,
    scroll: true,
    scrollSensitivity: 150,
    onEnd: function (evt) {
        if (evt.oldIndex === evt.newIndex) {
            return;
        }

        var song = JSON.parse($(evt.item).data("modal-songObject"));
        var songId = song.Position;
        var position = evt.newIndex;

        if (!Number.isSafeInteger(songId) || !Number.isSafeInteger(position)) {
            buildAlertMessage("failed_changing_position_of_song!", "danger");
            return;
        }

        var data = {
            "entryId": song.EntryId,
            "songId": songId,
            "position": position
        };

        $.ajax({
            url: "api/setposition",
            type: "POST",
            data: JSON.stringify(data),
            contentType: "application/json; charset=utf-8",
            success: function(data, textStatus, jqXHR) {
                buildAlertMessage("successfully_changed_position_of_song.", "success");
                $("#refresh-playlist").click();
            },
            error: function(jqXHR, textStatus, errorThrown) {
                $("#refresh-playlist").click();
                buildAlertMessage("failed_changing_position_of_song!", "danger");
            }
        });
    }
});
