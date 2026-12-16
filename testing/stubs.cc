// The headless desktop tests link without configuration.cc or the GL renderer.
#include "configuration.hh"
#include "controllerhost.hh"

#include <stdexcept>

Config config;

std::unique_ptr<input::ControllerHost> input::ports() {
	throw std::logic_error("recorded events must not open live controller ports");
}
