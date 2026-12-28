#pragma once

#include <memory>

#include "bathynomos-shell-client/shell_client.h"

namespace bathynomos {

class SelfTestController;
struct SelfTestSetup;

std::unique_ptr<SelfTestController> newSelfTestController(SelfTestSetup setup);

} // namespace bathynomos
