# Меню State в списке Pull requests и меню Projects, которое показывает
# проекты и репозитории организации Azure DevOps без рабочей копии.
# Имена организаций, проектов и репозиториев показываются как есть.

# Варианты меню State; в элементе управления показывается выбранный.
orchestrator-browse-state-open = Открытые
orchestrator-browse-state-all = Все состояния
orchestrator-browse-state-draft = Черновики
orchestrator-browse-state-merged = Слитые
# Закрыто без слияния; в Azure DevOps это называется abandoned.
orchestrator-browse-state-closed = Закрытые или отменённые

# Элемент управления, открывающий меню Projects.
orchestrator-browse-projects = Обзор
# Кнопка строки меню, которая снова загружает проекты организации.
orchestrator-browse-projects-refresh = Обновить проекты { $organization }
orchestrator-browse-projects-loading = Загрузка проектов…
orchestrator-browse-projects-empty = Нет репозиториев
# Под длинным списком — строки, которые в него не попали.
orchestrator-browse-projects-more = Показать ещё репозитории (осталось: { $count })
# Под списком, когда показано столько репозиториев, сколько вмещает одно представление.
orchestrator-browse-projects-full = Показано репозиториев: { $count }; удалите один, чтобы добавить другой
