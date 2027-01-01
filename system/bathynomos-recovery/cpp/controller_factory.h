#pragma once

#include <memory>

#include "bathynomos-shell-client/shell_client.h"

namespace bathynomos {

class RecoveryController;
struct RecoverySetup;

std::unique_ptr<RecoveryController> newRecoveryController(RecoverySetup setup);

} // namespace bathynomos
