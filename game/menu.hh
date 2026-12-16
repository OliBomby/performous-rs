#pragma once

#include "configuration.hh"
#include "song_fwd.hh"
#include "performous-core/src/menu.rs.h"

#include <memory>

class Game;

std::unique_ptr<menus::PanelAdapter> makePanels(Game& game);
