// The headless desktop tests link without configuration.cc or the GL renderer.
#include "configuration.hh"
#include "controllerhost.hh"
#include "instruments.hh"

#include <stdexcept>

Config config;

std::unique_ptr<instrument::Primitives> instrument::primitives() {
	throw std::logic_error("unexpected GL instrument batch in a headless test");
}

std::unique_ptr<input::ControllerHost> input::ports() {
	throw std::logic_error("recorded events must not open live controller ports");
}
