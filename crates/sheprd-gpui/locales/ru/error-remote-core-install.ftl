# Ошибки установки herdr-core (Herdr 2) на SSH-хост, облачную машину или
# дистрибутив WSL. curl, sha256sum и shasum — имена команд.

error-remote-core-install-checksum = загруженный herdr-core не совпадает с закреплённой контрольной суммой
error-remote-core-install-dir = папка установки herdr-core должна быть абсолютным путём
error-remote-core-install-no-build = для этой машины нет сборки herdr-core
error-remote-core-install-no-checksum-tool = на машине нет sha256sum или shasum для проверки herdr-core
error-remote-core-install-no-curl = на машине нет curl для загрузки herdr-core
# $target — имя сборки herdr-core, например linux-x86_64.
error-remote-core-install-no-pinned-build = в закреплённом релизе herdr-core нет подходящей сборки { $target }
error-remote-core-install-pinned = закреплённый релиз herdr-core нечитаем
error-remote-core-install-unfinished = установщик herdr-core не завершился
