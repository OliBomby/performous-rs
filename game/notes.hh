#pragma once

#include <cstdint>
#include <map>
#include <string>
#include "performous-core/src/charts.rs.h"

namespace Note {
	enum class Type { FREESTYLE = 'F', NORMAL = ':', GOLDEN = '*', GOLDENRAP = 'G', SLIDE = '+', SLEEP = '-', RAP = 'R',
	  TAP = '1', HOLDBEGIN = '2', HOLDEND = '3', ROLL = '4', MINE = 'M', LIFT = 'L'};
}

using Notes = rust::Vec<charts::SungNote>;

using VocalTrack = charts::VocalPart;

enum class GameDifficulty {
	NORMAL,
	HARD,
	PERFECT
};

enum class DanceDifficulty : int {
	BEGINNER,
	EASY,
	MEDIUM,
	HARD,
	CHALLENGE,
	COUNT
};
