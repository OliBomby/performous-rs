/*
    Scripts related to the search tab.
    Most of these are click events on the search tab.
*/
"use strict";

// Initialize once, before the first database response. The typeahead
// plugin ignores new options after it has attached to the input.
(function () {
    var input = $("#search-field");
    var latestRequest = 0;
    var limit = 10;
    var songs = [];
    var names = [];

    // Match the plugin's stable ranking without sorting every hit. Only
    // prefix matches are guaranteed to survive later, higher-ranked hits.
    function suggest(query, process) {
        var term = query.toLowerCase();
        var prefixes = [], exactCase = [], other = [];
        for (var i = 0; i < names.length; ++i) {
            var position = names[i].indexOf(term);
            if (position === 0) {
                prefixes.push(songs[i]);
                if (prefixes.length === limit) break;
            } else if (position > 0 && exactCase.length < limit) {
                if (songs[i].name.indexOf(query) !== -1) {
                    exactCase.push(songs[i]);
                } else if (other.length < limit) {
                    other.push(songs[i]);
                }
            }
        }
        process(prefixes.concat(exactCase, other).slice(0, limit));
    }

    input.typeahead({
        source: suggest,
        autoSelect: false,
        items: limit,
        select: function () {
            var val = this.$menu.find(".active").data("value");
            if (val) {
                if (addSong(JSON.stringify(val))) {
                    input.val("");
                }
            } else {
                $("#search-database").click();
            }
            this.hide();
        }
    });

    $("#search-tab").click(function () {
        var request = ++latestRequest;
        $.get("api/getDataBase.json?sort=artist&order=ascending", function (data) {
            if (request !== latestRequest) {
                return;
            }
            songs = data;
            names = songs.map(function (song) { return song.name.toLowerCase(); });
            if (input.is(":focus")) {
                input.typeahead("lookup");
            }
        });
    });
})();

/*
    When the search button is pressed an API call will be made with the given query.
    This will result into a list of song which match the criteria.
    First the current list will be cleared up for the new search results.
    Then the results will be appended to the list.
    If there are no matches found an alert will pop up telling so.
*/
$("#search-database").click(function (e, callback) {
    var query = $("#search-field").val();
    if(query.length == 0) {
        $.get("api/getDataBase.json?sort=artist&order=ascending", function (data) {
            var database = data;
            clearList("searched-songs");

            $.each(database, function (iterator, songObject) {
                var songMeta = "";
                songMeta += songObject.Language.length > 0 ? " | " + escapeHtml(songObject.Language) : "";
                songMeta += songObject.Edition.length > 0 ? " | " + escapeHtml(songObject.Edition) : "";
                songMeta += songObject.ProvidedBy.length > 0 ? " | " + escapeHtml(songObject.ProvidedBy) : "";
                songMeta += songObject.Comment.length > 0 ? " | " + escapeHtml(songObject.Comment) : "";
                var errorMeta = songObject.HasError ? "⚠️" : "";
                $("#searched-songs").append("<a href=\"#\" id=\"searched-songs-" + iterator + "\" class=\"list-group-item\" >" + errorMeta + escapeHtml(songObject.Artist) + " - " + escapeHtml(songObject.Title) + songMeta + "<span class=\"glyphicon glyphicon-plus\"></span></a>");
                $("#searched-songs-" + iterator).data("songObject", JSON.stringify(songObject));
            });

            if(database.length === 0) {
                buildAlertMessage("no_songs_found_with_current_filtery.", "warning");
            }
            if(typeof callback === "function") {
                callback();
            }
        });
        return;
    }
    var searchData = {
        "query": query,
    };

    $.ajax({
        url: "api/search",
        type: "POST",
        data: JSON.stringify(searchData),
        contentType: "application/json; charset=utf-8",
        success: function(data, textStatus, jqXHR) {
            var database = data;

            clearList("searched-songs");
            $.each(database, function (iterator, songObject) {
                var songMeta = "";
                songMeta += songObject.Language.length > 0 ? " | " + escapeHtml(songObject.Language) : "";
                songMeta += songObject.Edition.length > 0 ? " | " + escapeHtml(songObject.Edition) : "";
                songMeta += songObject.ProvidedBy.length > 0 ? " | " + escapeHtml(songObject.ProvidedBy) : "";
                songMeta += songObject.Comment.length > 0 ? " | " + escapeHtml(songObject.Comment) : "";
                var errorMeta = songObject.HasError ? "⚠️" : "";
                $("#searched-songs").append("<a href=\"#\" id=\"searched-songs-" + iterator + "\" class=\"list-group-item\" >" + errorMeta + escapeHtml(songObject.Artist) + " - " + escapeHtml(songObject.Title) + songMeta + "<span class=\"glyphicon glyphicon-plus\"></span></a>");
                $("#searched-songs-" + iterator).data("songObject", JSON.stringify(songObject));
            });

            if(database.length === 0) {
                buildAlertMessage("no_songs_found_with_current_filter.", "warning");
            }
            if(typeof callback === "function") {
                callback();
            }
        },
        error: function(jqXHR, textStatus, errorThrown) {
            
        }
    });
});

/*
    Whenever the return key (enter key) is pressed within the search field an API call is made.
    This will retrieve the matching search results.
    If no results are found an alert will be shown telling so.
*/
$("#search-field").keypress(function (e) {
    if (e.which === 13) {
        $("#search-database").click();
    }
});

/*
    Whenever a row is clicked in the list retrieve the song from the attribute.
    Then it will make a request to add the song to the current playlist.
    If it succeeds the player will be redirected to the playlist screen.
    If it fails the player will notice an alert box saying what did go wrong.
*/
$("#searched-songs").on("click", "a", function () {
    var songObjectToSend = $(this).data("songObject");
    addSong(songObjectToSend);
});
