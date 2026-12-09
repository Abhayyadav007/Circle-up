export type UpiLinkInput = {
  payeeAddress: string;
  payeeName: string;
  amountMinor: number;
  currency: string;
  note: string;
  reference: string;
};

const enc = encodeURIComponent;

/** `upi://pay` intent link. Every value is percent-encoded so nothing can inject extra params. */
export function buildUpiLink(i: UpiLinkInput): string {
  const amount = `${Math.floor(i.amountMinor / 100)}.${String(i.amountMinor % 100).padStart(2, "0")}`;
  return (
    "upi://pay?" +
    [
      `pa=${enc(i.payeeAddress)}`,
      `pn=${enc(i.payeeName)}`,
      `am=${amount}`,
      `cu=${enc(i.currency)}`,
      `tn=${enc(i.note)}`,
      `tr=${enc(i.reference)}`,
    ].join("&")
  );
}
