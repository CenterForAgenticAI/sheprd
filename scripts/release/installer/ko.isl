; The installer's own Korean text, on top of Inno Setup's
; compiler:Languages\Korean.isl. Inno Setup reads this file as UTF-8 only
; with its byte order mark, so keep it. %1 is the argument the script passes;
; keep every name, and keep "herdr-gpui" and file paths as they are.

[CustomMessages]
AddToPath=터미널과 에이전트에서 쓰도록 sheprd를 PATH에 추가
; The protocol's name in Windows' default apps list; %1 is the app's name.
LinkName=%1 링크
; The folder context menu's command; %1 is the app's name.
OpenIn=%1에서 열기
; %1 is the path of sheprd-automate.exe.
AutomateDidNotStop=%1의 자동화 데몬이 멈추지 않았습니다. sheprd-automate stop으로 실행 중인 작업을 멈춘 뒤 설치 프로그램을 다시 실행하세요.
AutomateStillRunning=%1의 자동화 데몬이 아직 실행 중입니다. 데몬을 종료한 뒤 설치 프로그램을 다시 실행하세요.
CoreNotMoved=교체를 위해 %1에서 실행 중인 Herdr 데몬을 옮기지 못했습니다. herdr-core를 종료한 뒤 설치 프로그램을 다시 실행하세요.
