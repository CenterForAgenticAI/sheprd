# Поле поиска над списком боковой панели и результаты, заменяющие список при вводе запроса.

# Как скринридер называет поле и его подсказка в фокусе.
sidebar-search-spaces-label = Поиск пространств
sidebar-search-spaces-placeholder = Устройства, рабочие деревья, ветки, PR, заметки, сессии, трассы
sidebar-search-devices-label = Поиск устройств
sidebar-search-devices-placeholder = Поиск устройств и агентов
sidebar-search-clear = Очистить поиск
sidebar-search-no-matches = нет совпадений
# Заголовки групп результатов, строчными как в боковой панели.
sidebar-search-devices = устройства
sidebar-search-worktrees = рабочие деревья
sidebar-search-branches = ветки
sidebar-search-pull-requests = pull request
sidebar-search-notes = заметки
# Рядом с найденным устройством: сколько у него рабочих пространств.
sidebar-search-spaces = { $count ->
    [one] { $count } пространство
    [few] { $count } пространства
   *[other] { $count } пространств
}

sidebar-search-sessions = сессии
sidebar-search-traces = трассы
sidebar-search-traces-searching = Поиск трасс…
sidebar-search-traces-failed = Не удалось найти историю трасс
