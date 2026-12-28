#include "bathynomos-self-test/controller_factory.h"

#include "bathynomos-self-test/src/bridge/controller.cxxqt.h"

namespace bathynomos {

std::unique_ptr<SelfTestController> newSelfTestController(SelfTestSetup setup)
{
    return std::make_unique<SelfTestController>(std::move(setup));
}

} // namespace bathynomos
