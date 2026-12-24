# umask and the rights of new files.
umask
umask 077
umask
: > /tmp/private
mkdir /tmp/private-folder
umask 022
: > /tmp/public
stat -c '%a %n' /tmp/private /tmp/private-folder /tmp/public
