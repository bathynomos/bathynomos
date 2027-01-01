#include "bathynomos-recovery/controller_factory.h"

#include "bathynomos-recovery/src/bridge/controller.cxxqt.h"

namespace bathynomos {

std::unique_ptr<RecoveryController> newRecoveryController(RecoverySetup setup)
{
    return std::make_unique<RecoveryController>(std::move(setup));
}

} // namespace bathynomos
