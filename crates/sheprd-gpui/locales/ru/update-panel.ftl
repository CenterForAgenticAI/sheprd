# Обновления приложения: проверка GitHub на наличие нового релиза, загрузка,
# установка и показ заметок о релизе. Версии и заметки — данные.

update-panel-title = Обновления приложения
update-panel-subtitle = Обновления из GitHub
update-panel-close = Закрыть
update-panel-current-version = Текущая версия
update-panel-latest-version = Последняя версия
update-panel-not-known = Пока неизвестно
update-panel-whats-new = Что нового
# $reason объясняет причину словами самого обновлятора.
update-panel-disabled = Обновления внутри приложения недоступны: { $reason }
update-panel-idle = Проверить GitHub на наличие нового релиза приложения.
update-panel-checking = Проверка обновлений...
update-panel-current = У вас установлена последняя доступная версия.
update-panel-available = Доступна новая версия приложения.
update-panel-verifying = Загрузка завершена. Проверка обновления...
update-panel-downloading = Загрузка обновления
update-panel-downloading-version = Загрузка { $version }
update-panel-ready-windows = Загрузка и подпись издателя проверены. Установите, когда будете готовы: Sheprd закроется, запустится установщик и приложение откроется снова; демон и сеансы терминала продолжат работать.
update-panel-ready = Загрузка проверена. Установите, когда будете готовы; системные пакеты могут запросить аутентификацию администратора.
update-panel-installing = Подготовка установки и перезапуска. Sheprd закроется, когда обновление будет готово.
update-panel-homebrew = Доступна новая версия приложения. Homebrew установит её, при необходимости обновив метаданные пакета.
update-panel-restart-needed = Установлена версия { $version }. Перезапустите, чтобы завершить; демон и сеансы терминала продолжат работать.
update-panel-restarting = Запуск обновлённого приложения...
update-panel-cancelling = Отмена обновления... Ожидание завершения или тайм-аута текущего ввода-вывода.
update-panel-failed = Не удалось обновить: { $error }
# Пока системный пакет или Homebrew устанавливает обновление.
update-panel-step-approve = Подтвердите системный запрос аутентификации, чтобы установить пакет...
update-panel-step-asking = Запрос Homebrew на обновление cask...
update-panel-step-checking = Проверка установленной версии Homebrew cask...
# $line — строка, которую вывел Homebrew, показывается как есть.
update-panel-step-homebrew = Homebrew: { $line }
update-panel-step-preparing = Подготовка установки...
update-panel-step-refreshing = Обновление метаданных Homebrew командой brew update...
update-panel-step-retrying = Повторная попытка обновления Homebrew cask после обновления метаданных...
update-panel-step-starting = Запуск Homebrew...
# Под индикатором прогресса. $amount — десятичные мегабайты с одним знаком.
update-panel-megabytes = { $amount } МБ
update-panel-downloaded = загружено { $received }
update-panel-progress = { $received } из { $total }
update-panel-percent = { $percent }%
update-panel-verified-note = Загрузки проверяются перед установкой. Демон и сеансы терминала продолжат работать.
# Показывается только в синтетическом предпросмотре обновления в QA.
update-panel-preview = Предпросмотр QA
update-panel-preview-note = Только синтетическое состояние обновления. Сеть и установка не используются. Закрытие или Escape скрывает этот предпросмотр.
update-panel-manual-releases = Релизы вручную
update-panel-release-notes = Заметки о релизе
update-panel-retry = Повторить
update-panel-check = Проверить обновления
update-panel-download = Загрузить
update-panel-install = Установить обновление
update-panel-upgrade = Обновить через Homebrew
update-panel-restart = Перезапустить
update-panel-cancel = Отмена
update-panel-update-all = Обновить все Sheprd…

update-panel-open-failed = Не удалось открыть окно обновлений приложения.
