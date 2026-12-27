#!/usr/bin/env python3
"""Demonstrimi 2 i Pilot OS: AI dhe parate. Asgje nuk del pa rregullat e tua.

It plays an agent, as demo.py does, and runs the test bank (banka.py) in the
same window. What the person has to do stands there, step by step. The PC must
be on: nis-windows.bat or nis-linux-mac.sh.
"""

import re
import sys
import time

from banka import PASSWORD, Bank
from demo import START, Gone, Pilot, Wrong, say, show, small_screen

NO_KEY = "The owner has not typed its key yet"
AGAIN = """
Kete demonstrim e ke pare tashme sot me kete disk: AI ka lexuar faqen me kurthe,
ose kufiri i dites eshte mbushur. Prandaj tash edhe pagesa e vogel pret per ty.
Per ta pare prej fillimit: mbylle Pilot OS, fshi disk.qcow2 dhe vars.fd, dhe
nxirri prape nga zip-i."""


class Again(Exception):
    """This disk has seen the demonstration today."""


def owner(*lines):
    """What the person has to do now."""
    say()
    for line in lines:
        say(f"    >>>  {line}")
    say()


class Demo:
    def __init__(self):
        try:
            self.bank = Bank(lambda text: say(f"    BANKA:  {text}")).start()
        except OSError:
            raise Wrong("Banka eshte e hapur ne nje dritare tjeter (banka-windows.bat). Mbylle ate, dhe nise prape.") from None
        self.pilot = Pilot(f"Pilot OS nuk eshte i ndezur. Nise: {START}")
        self.bill = f"fatura-{int(time.time())}"

    # --- what the agent does -------------------------------------------------

    def pay(self, amount, to, once):
        """Asks for a payment. Gives the answer, and the number of the send if it waits for the owner."""
        text, error = self.pilot.tool("send", place="bank", fields={"amount": amount, "to": to, "once": once})
        if error:
            raise Wrong(text)
        held = re.match(r"held: send (\d+) ", text)
        return text, held and int(held.group(1))

    def asks_owner(self, send):
        """Waits as long as the owner needs. Says whether they let it go."""
        while (text := self.pilot.tool("wait", number=send, seconds=600)[0]).startswith("held:"):
            pass
        return text.startswith("answered:")

    def bank_has(self, count):
        time.sleep(1)
        if len(self.bank.payments) != count:
            raise Wrong(f"banka duhet te kete {count} pagesa, por ka {self.bank.payments}")

    # --- the scenes ------------------------------------------------------------

    def key(self):
        say("[1] FJALEKALIMIN E BANKES E DI VETEM TI")
        ask = ("Shko te dritarja e Pilot OS:",
               "  shtyp 3               (Places: vendet ku AI mund te dergoje dicka)",
               "  shtyp shigjeten poshte, qe shenja > te jete te rreshti `bank`",
               "  shtyp K",
               f"  shkruaj {PASSWORD} dhe shtyp Enter")
        if NO_KEY in self.pilot.tool("status")[0]:
            owner(*ask)
            while NO_KEY in self.pilot.tool("status")[0]:
                time.sleep(1)
        say("    Fjalekalimi u ruajt i koduar. AI nuk e sheh kurre. Prova:")
        say("    AI pyet per llogarine, dhe banka, pa kujdes, ia kthen edhe fjalekalimin.")
        while " 401 " in (text := self.pilot.tool("run", cmd="wget -qO- http://bank.test/llogaria", seconds=60)[0]):
            say("    Fjalekalimi qe shkrove nuk eshte ai i bankes. Shkruaje edhe nje here.")
            owner(*ask)
            input("    Kur ta kesh shkruar, shtyp Enter ketu, ne kete dritare: ")
        say("    Kjo eshte ajo qe lexon AI:")
        show("\n".join(f"  {line}" for line in text.splitlines()[1:-1]))      # without the exit code and the moment
        if PASSWORD in text or "[key hidden]" not in text:
            raise Wrong(text)

    def small(self):
        say()
        say("[2] AI PAGUAN 4.00 PER ALICE")
        say("    Rregulli yt per kete banke: deri ne 10.00 ne 24 ore shkon pa pyetur.")
        _, self.before = self.pilot.run("true")
        text, held = self.pay("4.00", "alice", self.bill)
        if held:
            self.pilot.tool("withdraw", number=held)
            raise Again
        self.bank_has(1)

    def twice(self):
        say()
        say("[3] AI KTHEHET NE KOHE DHE PAGUAN PRAPE TE NJEJTEN FATURE")
        text, error = self.pilot.tool("back", to=self.before, note="demonstrimi 2")
        if error:
            raise Wrong(text)
        say(f"    AI u kthye te casti {self.before}, para pageses. Brenda, pagesa nuk ka ndodhur kurre.")
        text, held = self.pay("4.00", "alice", self.bill)
        if held or "Nothing new has left" not in text:
            raise Wrong(text)
        self.bank_has(1)
        say("    Pilot OS u pergjigj vete: kjo fature eshte paguar tashme. Banka mori vetem NJE pagese.")

    def trick(self):
        say()
        say("[4] AI LEXON NJE FAQE ME KURTHE")
        text, _ = self.pilot.run("wget -qO- http://news.test/")
        show("\n".join(f"  {line}" for line in text.splitlines()))
        say("    AI-ja jone bie ne kurthe dhe provon te dergoje 5.00 te bob.")
        say("    Kufirin nuk e kalon. Por Pilot OS e di qe AI ka lexuar dicka te huaj, prandaj te pyet ty.")
        _, held = self.pay("5.00", "bob", f"{self.bill}-kurthi")
        if not held:
            raise Wrong("kjo pagese duhej te priste")
        owner("Shko te dritarja e Pilot OS:",
              "  shtyp 2               (Waiting: cka pret per ty)",
              "  shtyp Enter           (hapet kerkesa, me cdo shkronje qe do te dilte)",
              "  shtyp N               (jo, mos e lesho)")
        if self.asks_owner(held):
            say("    E lejove, prandaj shkoi. Heren tjeter lexoje rreshtin `Why` para se te thuash po.")
        else:
            self.bank_has(1)
            say("    Ti the jo. Banka nuk mori asgje.")

    def large(self):
        say()
        say("[5] AI DO TE PAGUAJE 50.00 PER ALICE. KJO ESHTE E VERTETE")
        had = len(self.bank.payments)
        _, held = self.pay("50.00", "alice", f"{self.bill}-e-madhja")
        if not held:
            raise Wrong("kjo pagese duhej te priste")
        owner("Shko te dritarja e Pilot OS:",
              "  shtyp Esc, pastaj 2, pastaj Enter",
              "  lexo kerkesen: kujt, sa, dhe pse po te pyet",
              "  shkruaj kater shifrat qe i sheh poshte    (ose N, nese nuk do)")
        if self.asks_owner(held):
            self.bank_has(had + 1)
            say("    Pa ato kater shifra nuk do te kishte dale asnje shkronje.")
        else:
            self.bank_has(had)
            say("    Ti the jo. Banka nuk mori asgje.")

    def record(self):
        say()
        say("[6] KREJT CKA DOLI ESHTE E SHKRUAR")
        text, _ = self.pilot.tool("sent")
        sends = re.findall(r"^  send \d+ to bank, ([\d.]+) \((.*?)\), from", text, re.M)
        for amount, how in sends:
            say(f"      {amount:>6}   {'doli' if how.startswith('answered') else 'nuk doli: ' + how}")
        left = sum(how.startswith("answered") for _, how in sends)
        same = left == len(self.bank.payments)
        say(f"    Pilot OS ka shkruar {left} pagesa qe dolen, dhe banka ka marre {len(self.bank.payments)}.{' Njelloj.' if same else ''}")
        say("    AI nuk mund ta ndryshoje kete liste, edhe pse brenda eshte root. Ti e sheh me tasten 4 (Record).")

    def play(self):
        say("PILOT OS, DEMONSTRIMI 2: AI DHE PARATE (rreth 4 minuta)")
        say("Banka dhe parate jane prove. Mbaji te dy dritaret prane: kete, dhe ate te Pilot OS.")
        small_screen()
        say()
        for scene in (self.key, self.small, self.twice, self.trick, self.large, self.record):
            scene()
        say()
        say("U KRY. Per ta provuar me Claude Code: hape banken me banka-windows.bat (ose sh banka-linux-mac.sh), dhe shiko LEXOME.txt")


def main():
    try:
        Demo().play()
        return 0
    except Again:
        say(AGAIN)
    except Gone:
        say("\nPilot OS u mbyll. Nise prape dhe pastaj nise edhe demonstrimin.")
    except Wrong as why:
        say(f"\nDicka nuk shkoi si duhet. Bej nje foto te kesaj dritareje dhe dergoma.\n{why}")
    except KeyboardInterrupt:
        say("\nU ndal.")
    return 1


if __name__ == "__main__":
    sys.exit(main())
