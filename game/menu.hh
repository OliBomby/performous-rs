#pragma once

#include "configuration.hh"
#include "song_fwd.hh"
#include "performous-core/src/menu.rs.h"

#include <memory>

class Game;
class Songs;

std::unique_ptr<menus::PanelHost> makePanels(Game& game, Songs& songs);
