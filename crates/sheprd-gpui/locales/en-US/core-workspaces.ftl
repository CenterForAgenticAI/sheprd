# Workspaces the app keeps for Herdr 2 terminals, which herdr-core has none of.

# The workspace a window with no Herdr 1 installed starts with: its first
# terminal opens in the user's home folder.
core-workspaces-default = Home
# Why a new workspace was not kept. $host and $most are the most one host
# keeps, $total and $most the most all hosts keep together.
core-workspaces-too-many = Too many workspaces: a host keeps { $host } at most, and all hosts { $total }. Close one to make room.
core-workspaces-host-full = This host has { $most } workspaces, the most it keeps. Close one to make room.
core-workspaces-all-full = Your hosts have { $most } workspaces together, the most Sheprd keeps. Close one to make room.
core-workspaces-folder-too-long = This folder's path is too long to keep as a workspace.
core-workspaces-invalid = This workspace could not be kept.
