/*
    Helper functions for translated alerts.
*/
"use strict";

/*
    Function which builts an alert message and gives it a specific type.
    All bootstrap alert types are available:
        - alert-success
        - alert-info
        - alert-warning
        - alert-danger
    The alert dismisses automaticly after 3 seconds.
*/
function buildAlertMessage(message, messageType) {
    var container = $("<div class='container-fluid'>").appendTo("#alert-messages");
    var alert = $("<div class='alert alert-dismissable'>").addClass("alert-" + messageType).appendTo(container);
    $("<button type='button' class='close' aria-label='Close'>&times;</button>")
        .on("click", function () { container.remove(); }).appendTo(alert);
    alert.append(document.createTextNode(translations[message] || message));
    window.setTimeout(function () {
        alert.fadeTo(500, 0).slideUp(500, function () {
            container.remove();
        });
    }, 3000);
}
