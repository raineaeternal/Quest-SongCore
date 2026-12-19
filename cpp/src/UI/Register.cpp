#include "UI/Register.hpp"

#include "LevelSelect.hpp"
#include "SongLoader/NavigationControllerUpdater.hpp"
#include "UI/ColorsOptions.hpp"
#include "UI/DeleteLevelButton.hpp"
#include "UI/PlayButtonsUpdater.hpp"
#include "UI/ProgressBar.hpp"
#include "UI/RefreshSongButton.hpp"
#include "UI/RequirementsListManager.hpp"

#include "lapiz/zenject/Zenjector.hpp"
#include "lapiz/utilities/ZenjectExtensions.hpp"
#include "Zenject/FromBinderNonGeneric.hpp"
#include "Zenject/ConcreteBinderGeneric_1.hpp"

namespace SongCore::UI {
    void RegisterUI() {
        Lapiz::Zenject::Zenjector::Get()->Install(Lapiz::Zenject::Location::Menu, [](::Zenject::DiContainer* container) {
            container->BindInterfacesAndSelfTo<SongLoader::NavigationControllerUpdater*>()->AsSingle()->NonLazy();
            container->BindInterfacesAndSelfTo<PlayButtonsUpdater*>()->AsSingle()->NonLazy();
            container->BindInterfacesAndSelfTo<RequirementsListManager*>()->AsSingle()->NonLazy();
            container->BindInterfacesAndSelfTo<ColorsOptions*>()->AsSingle()->NonLazy();
            container->BindInterfacesAndSelfTo<ProgressBar*>()->AsSingle()->NonLazy();
            container->BindInterfacesAndSelfTo<DeleteLevelButton*>()->AsSingle()->NonLazy();
            container->BindInterfacesAndSelfTo<RefreshSongButton*>()->AsSingle()->NonLazy();
            container->BindInterfacesAndSelfTo<LevelSelect*>()->AsSingle()->NonLazy();
        });
    }
}
