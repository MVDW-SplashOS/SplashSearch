#!/usr/bin/env python3
"""Makes data/drawn.txt of the config.json of PixAI Tagger: a line for each
number the model gives. `!Name` is somebody, `=Name|English name` what they are from, an empty line what
is not shown: nothing for grown-ups only, no remarks about bodies, nothing about
how a picture was made or by whom."""
import json, re, sys

# as whole words, the beginnings of words (…*)
NOT = """
sex* anal anus ass asses butt butts buttjob* breast* boob* sideboob underboob backboob cleavage cleft areola* nipple* nippl* pussy vagina* vulva penis* phallic dick cock cocks testic* scrotum
erection* cum cumshot cumdrip cumdump ejacul* orgasm* masturb* handjob* footjob* blowjob* fellatio cunnilingus paizuri *job oral deepthroat irrumatio rape* molest* grop* fondl* grab grabbing
nude* naked topless bottomless undress* unbutton* undone uncensor* censor* mosaic decensor* bdsm bondage bound shibari restrain* gag gagged ballgag gagging slave slavery leash* collar_pull femdom maledom
dominatrix spank* fetish* kink* hentai ecchi loli lolicon shota* oppai toddlercon lingerie panties panty pantyshot* pantie* thong g-string underwear* bra bras braless strapless_bra crotch* crotchless cameltoe
groin pubic pubes thigh thighs thighlet thigh_gap curvy wide_hips hips navel navels midriff stomach belly bellies armpit* flat_chest pectoral* pecs bulge* bara skindentation see-through* revealing* skimpy
tentacle* insect_sex futa* newhalf hetero yuri yaoi incest* selfcest bestial* zoophil* interspecies impregnat* pregnan* lactat* breastfeed* milking condom* dildo* vibrator* aphrodisiac prostitut* stripper* striptease strip
pole_dancing exhibition* voyeur* upskirt* skirt_lift* clothes_lift* *_lift lift lifting_own_clothes *_pull *_aside aside *_slip slip wardrobe_malfunction covering* convenient* shiny_skin wet_clothes torn* trembling aroused
heavy_breathing in_heat ahegao fucked* saliva* drool* licking sucking tongue_out straddl* mounting position missionary doggystyle spitroast gangbang orgy threesome foursome mmf ffm mff group_sex after_* before_*
spread* presenting bent_over all_fours top-down_bottom-up on_bed bed_invitation seductive* suggestive naughty* pervert* lust* erotic* porn* nsfw virgin* deflor* hymen urethra* uterus womb x-ray internal* cervix
pee peeing urin* pooping scat feces fart* enema diaper* omorashi wetting vomit* guro gore* amput* decapit* severed corpse* dead* death* suicid* hanging_(suicide) noose blood* bleed* injur* wound* intestin* organs torture* strangl* choking behead* impal* stab* murder* necro* cannibal* vore
bikini* swimsuit_aside micro* leotard* highleg* playboy* bunny_girl reverse_bunny* bunnysuit* maebari pasties nippleless taut* tight* skin_tight bodystocking* fishnet* garter* loincloth* sarashi fundoshi buruma
age_difference age_progression aged_down child_on_child old_man ugly_man fat_man faceless* hypnosis mind_control corruption netorare cheating* cuckold* harem drunk* drug* smok* weed syringe* needle*
nazi* swastika* racis* mole mole_* *_mole scar_on_* sweat* steam* feet foot* soles toes toe* barefoot* toenail* bare_* legs hip* lap_pillow kabedon girl_on_top boy_on_top penetrat* insert* object_insertion* fingering finger_in* finger_*
size_difference giantess* facial tail_* bitch* whore slut* used_* humiliat* sadis* masoch* abuse* assault* defeat* captured hostage kidnap* cage* peril* ryona *_bdsm tribad* frott* scissor* rimming nursing* paisley_panties between_* on_lap
rating* commentary* translat* bad_* *_username artist_* signature watermark* web_address dated logo weibo* twitter* patreon* pixiv* facebook* instagram* deviantart* fanbox* fantia* gumroad* discord* youtube_username sample subscribestar* tumblr* copyright_name copyright_notice character_name
solo_focus *_focus feet_out_of_frame out_of_frame outside_border cropped* *_out_of_frame looking_at_* looking_to* cowboy_shot upper_body lower_body full_body multiple_views alternate_* adapted_* official_alternate* contemporary aged_up solo
clitor* foreskin phimosis precum bukkake onee-* indecency nudity french_kiss kneepits perineum gaping flaccid congress nelson mating_press prone_bone *sandwiched girl_sandwich split splits sitting_on_* lying_on_* mons
wedgie downblouse *exposure *fly hickey moaning torogao come_hither hitachi* *stimulation tanlines *_tan lowleg* dimples_of_venus linea_alba median_furrow chest_hair arm_hair leg_hair hairy latex* babydoll slingshot* negligee
bathing showering no_* unworn_* open_clothes open_shirt open_robe open_shorts open_kimono open_dress open_fly unzipped* partially_* crossdress* genderswap* *trap bisexual* interracial *dark_skin* dark-skinned* fat plump obese narrow_waist
shortstack petite asphyxiation shackles riding_crop frogtie suspension tied_up* ovum fertilization *_tug *_gap center_opening adjusting_swimsuit wet *under_clothes clothes_in_mouth reach-around instant_loss walk-in spoken_* mature*
abs *_abs toned* muscular* biceps obliques ribs nosebleed body_writing imminent* arched_back deep_skin pantylines profanity fivesome body_blush pokephilia *_connection peeking* poking pinching mind* assertive* *_opening chained rei_no_himo
undersized* against_* hand_under* lifting* pulling* petting smell smelling caught what reverse_outfit shirtless unusually* heart_o-ring o-ring* *_lock teasing *suspended* kissing* imminent_kiss *cutout* knees knees_* shared_* *_overhang
arms_* hands_* hand_* *_hair_ornament thick_* pointing_* facing_* sideways* *_inset disembodied* clothed* very_* lower_teeth* upper_teeth* round_teeth *_pupils over_* on_* from_* in_* own_* nape stirrup* handcuffs blindfold
""".split()
OK = "in_tree swimsuit blue_sky knee_boots hand_fan cat_hair_ornament flower_hair_ornament star_hair_ornament heart_hair_ornament bread_loaf chicken_leg footwear football footprints foot_bath crescent_moon needlework smokestack smoke smoking_pipe smoke_trail toe_shoes tightrope tail_light deadpan spreadsheet hippo hippopotamus hipster barefoot_sandals liftoff weightlifting forklift chairlift facial_hair facial_mark facial_tattoo strip_of_paper".split()

def rule(w):
    return ".*".join(re.escape(p) for p in w.split("*"))
whole = re.compile("|".join(f"(?:{rule(w)})" for w in NOT))
def shown(tag):
    if tag in OK: return True
    if whole.fullmatch(tag): return False
    return not any(whole.fullmatch(p) for p in re.split(r"[_\s()/]+", tag) if p)

PLAIN = {"1girl": "girl", "1boy": "boy", "1other": "", "no_humans": "", "anime_coloring": "anime"}
def general(t):
    if t in PLAIN: return PLAIN[t]
    if not shown(t) or not re.search(r"[a-z]{2}", t) or re.match(r"[:;=xX>]", t) and len(t) < 5: return ""
    if m := re.fullmatch(r"(\d+\+?|multiple_)(girls|boys|others)", t): return "" if m[2] == "others" else m[2]
    t = re.sub(r"_\((symbol|clothes|object|medium|creature|food|animal|flower|weapon|sky)\)$", "", t)
    return t.replace("_", " ")

SMALL = {"of", "the", "no", "ni", "wa", "ga", "wo", "to", "de", "and", "a", "in", "on", "at", "x", "from"}
def title(t):
    ws = t.replace("_", " ").split()
    out = " ".join(w if i and w in SMALL else re.sub(r"(^|[(/:\-.&])([^\W\d_])", lambda m: m[1] + m[2].upper(), w) for i, w in enumerate(ws))
    return re.sub(r"[^\W\d_]+", lambda m: UP.get(m[0], m[0]), out)

ENGLISH = dict(l.split("=") for l in """mahou shoujo madoka magica=Madoka Magica
boku no hero academia=My Hero Academia
kimetsu no yaiba=Demon Slayer
shingeki no kyojin=Attack on Titan
jojo no kimyou na bouken=JoJo's Bizarre Adventure
sousou no frieren=Frieren: Beyond Journey's End
kaguya-sama wa kokurasetai ~tensai-tachi no renai zunousen~=Kaguya-sama: Love Is War
fullmetal alchemist=Hagane no Renkinjutsushi
meitantei conan=Detective Conan
bishoujo senshi sailor moon=Sailor Moon
neon genesis evangelion=Evangelion
re:zero kara hajimeru isekai seikatsu=Re:Zero
kono subarashii sekai ni shukufuku wo!=KonoSuba
yahari ore no seishun lovecome wa machigatteiru.=Oregairu
ore no imouto ga konna ni kawaii wake ga nai=Oreimo
sono bisque doll wa koi wo suru=My Dress-Up Darling
go-toubun no hanayome=The Quintessential Quintuplets
kobayashi-san chi no maidragon=Miss Kobayashi's Dragon Maid
tensei shitara slime datta ken=That Time I Got Reincarnated as a Slime
code geass=Code Geass
seishun buta yarou=Bunny Girl Senpai
tate no yuusha no nariagari=The Rising of the Shield Hero
nanatsu no taizai=The Seven Deadly Sins
yakusoku no neverland=The Promised Neverland
dungeon meshi=Delicious in Dungeon
kusuriya no hitorigoto=The Apothecary Diaries
suzumiya haruhi no yuuutsu=The Melancholy of Haruhi Suzumiya
karakai jouzu no takagi-san=Teasing Master Takagi-san
komi-san wa komyushou desu=Komi Can't Communicate
mushoku tensei=Jobless Reincarnation
tonari no totoro=My Neighbor Totoro
sen to chihiro no kamikakushi=Spirited Away
howl no ugoku shiro=Howl's Moving Castle
mononoke hime=Princess Mononoke
majo no takkyuubin=Kiki's Delivery Service
kimi no na wa.=Your Name
tengen toppa gurren lagann=Gurren Lagann
toaru majutsu no index=A Certain Magical Index
toaru kagaku no railgun=A Certain Scientific Railgun
ansatsu kyoushitsu=Assassination Classroom
kill la kill=Kill la Kill
umamusume=Uma Musume""".split("\n"))
UP = {"Vii": "VII", "Xiv": "XIV", "Viii": "VIII", "Vi": "VI", "Iv": "IV", "Ix": "IX", "Xiii": "XIII", "Xii": "XII", "Xv": "XV", "Xvi": "XVI", "Iii": "III", "Ii": "II", "Sao": "SAO", "Jojo": "JoJo"}

def main(config):
    c = json.load(open(config))
    kinds = [k for k, n in c["tags_split"] for _ in range(n)]
    assert len(kinds) == len(c["tags"])
    out = []
    for i, (t, k) in enumerate(zip(c["tags"], kinds)):
        line = ""
        if k == "general":
            line = general(t)
            # (the rare ones are often wrong, and nobody read them all)
            if i >= 5000: line = ""
        elif k == "character":
            # (what it is from is a tag of its own, and what they wear does not matter)
            line = "!" + title(re.sub(r"_\(.*\)$", "", t))
            if t == "yor_briar": line += "|Yor Forger"
        elif k == "copyright" and t not in ("original", "real_life") and shown(t):
            line = "=" + title(re.sub(r"_\((series|classic|anime|game|manga|company|franchise)\)$", "", t))
            if e := ENGLISH.get(re.sub(r"_\(.*\)$", "", t).replace("_", " ")):
                line += "|" + e if e.lower() != line[1:].lower() else ""
        out.append(line)
    open(__file__.rsplit("/", 1)[0] + "/drawn.txt" if "/" in __file__ else "drawn.txt", "w").write("\n".join(out) + "\n")

if __name__ == "__main__":
    main(sys.argv[1])
