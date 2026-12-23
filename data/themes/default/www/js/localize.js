/*
    Localization features.
*/
"use strict";

/*
    Take the given selector as parent and find all 'text'.
    For every textnode run it through our localizer.
    This function is used in the 'localize' function.
*/
function localizeInternal(selector, key, value) {
    var textNodes = $(selector).find("*").contents().filter(function () {
        return this.nodeType === Node.TEXT_NODE && this.textContent.trim() === key;
    });

    textNodes.each(function () {
        this.textContent = value;
    });

    $("input[type=text]").each(function () {
        if ($(this).attr("placeholder") === key) {
            $(this).attr("placeholder", value);
        }
    });
}

// Keep translations separate from guest preferences and available without storage.
var translations = {};

function localize(selector) {
    $.each(translations, function (key, value) {
        localizeInternal(selector, key, value);
    });
}

$(function () {
    $.get("api/language", function (data) {
        translations = data;
        localize("head");
        localize("body");
    });
});
